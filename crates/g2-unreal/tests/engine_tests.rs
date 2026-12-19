//! End-to-end check of `UnrealEngine::attach` (pool/table discovery, layout calibration, reflection, typed
//! access, enum split arrays, template skipping, local-player chain) on a synthetic UE5-shaped process.
//! The layout below is the engine's real shape in miniature; the calibration must rediscover it.

use std::collections::HashMap;
use std::sync::Arc;

use g2_memory::fake::FakeMemory;
use g2_memory::{MemoryExt, ModuleImage, SharedMemory};
use g2_unreal::UnrealEngine;

const IMAGE_BASE: u64 = 0x1_4000_0000;
const TEXT_RVA: usize = 0x1000;
const DATA_RVA: usize = 0x2000;
const NAME_BLOCK: u64 = 0x2000_0000;
const CHUNK_TABLE: u64 = 0x3000_0000;
const CHUNK0: u64 = 0x3100_0000;
const OBJECTS: u64 = 0x4000_0000;
const FIELDS: u64 = 0x5000_0000;
const SLOTS: usize = 1100;
const SLOT_SIZE: u64 = 0x200;
const ITEM_SIZE: u64 = 0x18;

// Layout the calibration has to find.
const SUPER: u64 = 0x40;
const CHILDREN: u64 = 0x48;
const CHILD_PROPS: u64 = 0x50;
const PROPS_SIZE: u64 = 0x58;
const FUNC_NATIVE: u64 = 0xD8;
const CDO: u64 = 0x110;
const F_CLASS: u64 = 0x08;
const F_NEXT: u64 = 0x18;
const F_NAME: u64 = 0x20;
const P_DIM: u64 = 0x30;
const P_ELEM: u64 = 0x34;
const P_FLAGS: u64 = 0x38;
const P_OFFSET: u64 = 0x4C;
const P_EXTRA: u64 = 0x78;
const ENUM_NAMES: u64 = 0x40;

struct Builder {
    mem: Arc<FakeMemory>,
    image: Vec<u8>,
    block: Vec<u8>,
    cursor: usize,
    names: HashMap<String, i32>,
    next_slot: usize,
    next_field: u64,
    field_classes: HashMap<String, u64>,
}

impl Builder {
    fn new() -> Self {
        let mem = Arc::new(FakeMemory::new());
        mem.map(OBJECTS, SLOTS * SLOT_SIZE as usize);
        mem.map(FIELDS, 0x20000);
        let mut b = Builder {
            mem,
            image: vec![0; 0x4000],
            block: vec![0; 0x20000],
            cursor: 0,
            names: HashMap::new(),
            next_slot: 0,
            next_field: FIELDS,
            field_classes: HashMap::new(),
        };
        b.name("None");
        b.name("ByteProperty");
        b.pe_header();
        b
    }

    fn pe_header(&mut self) {
        let img = &mut self.image;
        img[0] = b'M';
        img[1] = b'Z';
        img[0x3C..0x40].copy_from_slice(&0x80i32.to_le_bytes());
        img[0x80..0x84].copy_from_slice(&0x4550u32.to_le_bytes());
        img[0x86..0x88].copy_from_slice(&2u16.to_le_bytes());
        img[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        let mut t = 0x80 + 24 + 0xF0;
        for (name, rva, ch) in [(".text", TEXT_RVA, 0x6000_0020u32), (".data", DATA_RVA, 0xC000_0040u32)] {
            img[t..t + name.len()].copy_from_slice(name.as_bytes());
            img[t + 8..t + 12].copy_from_slice(&0x1000i32.to_le_bytes());
            img[t + 12..t + 16].copy_from_slice(&(rva as i32).to_le_bytes());
            img[t + 36..t + 40].copy_from_slice(&ch.to_le_bytes());
            t += 40;
        }
    }

    fn name(&mut self, s: &str) -> i32 {
        if let Some(&i) = self.names.get(s) {
            return i;
        }
        let at = self.cursor;
        self.block[at..at + 2].copy_from_slice(&((s.len() as u16) << 6).to_le_bytes());
        self.block[at + 2..at + 2 + s.len()].copy_from_slice(s.as_bytes());
        self.cursor = (at + 2 + s.len() + 1) & !1;
        let index = (at / 2) as i32;
        self.names.insert(s.to_string(), index);
        index
    }

    fn ptr(&self, at: u64, v: u64) {
        self.mem.poke(at, &v.to_le_bytes());
    }
    fn i32(&self, at: u64, v: i32) {
        self.mem.poke(at, &v.to_le_bytes());
    }

    /// A UObject in the next table slot.
    fn obj(&mut self, name: &str, class: u64, outer: u64) -> u64 {
        let slot = self.next_slot;
        self.next_slot += 1;
        let a = OBJECTS + slot as u64 * SLOT_SIZE;
        let n = self.name(name);
        self.i32(a + 0x0C, slot as i32);
        self.ptr(a + 0x10, class);
        self.i32(a + 0x18, n);
        self.ptr(a + 0x20, outer);
        a
    }

    fn alloc(&mut self, size: u64) -> u64 {
        let a = self.next_field;
        self.next_field += (size + 0xF) & !0xF;
        a
    }

    /// An FProperty (not a UObject).
    fn field(&mut self, ty: &str, name: &str, offset: i32, elem: i32, extra0: u64, extra1: u64) -> u64 {
        let fc = match self.field_classes.get(ty) {
            Some(&fc) => fc,
            None => {
                let fc = self.alloc(0x10);
                let n = self.name(ty);
                self.i32(fc, n);
                self.field_classes.insert(ty.to_string(), fc);
                fc
            }
        };
        let f = self.alloc(0x100);
        let n = self.name(name);
        self.ptr(f + F_CLASS, fc);
        self.i32(f + F_NAME, n);
        self.i32(f + P_DIM, 1);
        self.i32(f + P_ELEM, elem);
        self.i32(f + P_OFFSET, offset);
        self.ptr(f + P_EXTRA, extra0);
        self.ptr(f + P_EXTRA + 8, extra1);
        f
    }

    fn props(&self, owner: u64, fields: &[u64], size: i32) {
        self.ptr(owner + CHILD_PROPS, fields.first().copied().unwrap_or(0));
        for w in fields.windows(2) {
            self.ptr(w[0] + F_NEXT, w[1]);
        }
        self.i32(owner + PROPS_SIZE, size);
    }

    fn finish(mut self) -> (Arc<FakeMemory>, Arc<ModuleImage>) {
        while self.next_slot < SLOTS {
            self.obj("None", 0, 0);
        }
        self.mem.map_bytes(NAME_BLOCK, self.block.clone());
        let mut table = vec![0u8; 0x10];
        table[..8].copy_from_slice(&CHUNK0.to_le_bytes());
        self.mem.map_bytes(CHUNK_TABLE, table);
        let mut items = vec![0u8; SLOTS * ITEM_SIZE as usize];
        for i in 0..SLOTS {
            let at = i * ITEM_SIZE as usize;
            items[at..at + 8].copy_from_slice(&(OBJECTS + i as u64 * SLOT_SIZE).to_le_bytes());
        }
        self.mem.map_bytes(CHUNK0, items);
        let img = &mut self.image;
        let pool = DATA_RVA + 0x40;
        img[pool + 0x0C..pool + 0x10].copy_from_slice(&(self.cursor as u32).to_le_bytes());
        img[pool + 0x10..pool + 0x18].copy_from_slice(&NAME_BLOCK.to_le_bytes());
        let arr = DATA_RVA + 0x200;
        img[arr..arr + 8].copy_from_slice(&CHUNK_TABLE.to_le_bytes());
        img[arr + 0x10..arr + 0x14].copy_from_slice(&0x10000i32.to_le_bytes());
        img[arr + 0x14..arr + 0x18].copy_from_slice(&(SLOTS as i32).to_le_bytes());
        img[arr + 0x18..arr + 0x1C].copy_from_slice(&1i32.to_le_bytes());
        img[arr + 0x1C..arr + 0x20].copy_from_slice(&1i32.to_le_bytes());
        self.mem.map_bytes(IMAGE_BASE, self.image.clone());
        (self.mem, Arc::new(ModuleImage::new(IMAGE_BASE, self.image)))
    }
}

struct Game {
    mem: Arc<FakeMemory>,
    ue: UnrealEngine,
    actor: u64,
    func: u64,
    net_role: u64,
    game_engine: u64,
    world: u64,
    pawn: u64,
    default_actor: u64,
}

fn build() -> Game {
    let mut b = Builder::new();
    let class = b.obj("Class", 0, 0);
    b.ptr(class + 0x10, class);
    let script_struct = b.obj("ScriptStruct", class, 0);
    let function = b.obj("Function", class, 0);
    let enum_class = b.obj("Enum", class, 0);
    let object = b.obj("Object", class, 0);
    let actor = b.obj("Actor", class, 0);
    b.ptr(actor + SUPER, object);
    let func = b.obj("K2_Foo", function, actor);
    b.ptr(actor + CHILDREN, func);
    b.ptr(func + FUNC_NATIVE, IMAGE_BASE + TEXT_RVA as u64 + 0x40);
    let default_actor = b.obj("Default__Actor", actor, 0);
    b.ptr(actor + CDO, default_actor);

    let vector = b.obj("Vector", script_struct, 0);
    let x = b.field("DoubleProperty", "X", 0, 8, 0, 0);
    let y = b.field("DoubleProperty", "Y", 8, 8, 0, 0);
    let z = b.field("DoubleProperty", "Z", 16, 8, 0, 0);
    b.props(vector, &[x, y, z], 24);
    let transform = b.obj("Transform", script_struct, 0);
    let rot = b.field("StructProperty", "Rotation", 0, 32, 0, 0);
    let tr = b.field("StructProperty", "Translation", 32, 24, vector, 0);
    b.props(transform, &[rot, tr], 96);

    // ENetRole with split name/value arrays (names pointer tagged in bit 0).
    let net_role = b.obj("ENetRole", enum_class, 0);
    let roles = ["ROLE_None", "ROLE_SimulatedProxy", "ROLE_AutonomousProxy", "ROLE_Authority"];
    let names_arr = b.alloc(8 * roles.len() as u64);
    let values_arr = b.alloc(8 * roles.len() as u64);
    for (i, r) in roles.iter().enumerate() {
        let n = b.name(r);
        b.i32(names_arr + i as u64 * 8, n);
        b.ptr(values_arr + i as u64 * 8, i as u64);
    }
    b.ptr(net_role + ENUM_NAMES, names_arr | 1);
    b.ptr(net_role + ENUM_NAMES + 8, values_arr);
    b.i32(net_role + ENUM_NAMES + 0x10, roles.len() as i32);

    // Engine / player chain classes.
    let gvc = b.obj("GameViewportClient", class, 0);
    b.ptr(gvc + SUPER, object);
    let engine = b.obj("Engine", class, 0);
    b.ptr(engine + SUPER, object);
    let f = b.field("ObjectProperty", "GameViewport", 0x100, 8, gvc, 0);
    b.props(engine, &[f], 0x110);
    let game_engine_c = b.obj("GameEngine", class, 0);
    b.ptr(game_engine_c + SUPER, engine);
    let gi_c = b.obj("GameInstance", class, 0);
    b.ptr(gi_c + SUPER, object);
    let f = b.field("ObjectProperty", "GameInstance", 0x108, 8, gi_c, 0);
    b.props(game_engine_c, &[f], 0x120);
    let f = b.field("ObjectProperty", "World", 0x100, 8, 0, 0);
    b.props(gvc, &[f], 0x108);
    let player_c = b.obj("Player", class, 0);
    b.ptr(player_c + SUPER, object);
    let lp_c = b.obj("LocalPlayer", class, 0);
    b.ptr(lp_c + SUPER, player_c);
    let inner = b.field("ObjectProperty", "LocalPlayers", 0, 8, lp_c, 0);
    let f = b.field("ArrayProperty", "LocalPlayers", 0x100, 16, inner, 0);
    b.props(gi_c, &[f], 0x110);
    let controller_c = b.obj("Controller", class, 0);
    b.ptr(controller_c + SUPER, actor);
    let pc_c = b.obj("PlayerController", class, 0);
    b.ptr(pc_c + SUPER, controller_c);
    let f = b.field("ObjectProperty", "PlayerController", 0x100, 8, pc_c, 0);
    b.props(player_c, &[f], 0x108);
    let pawn_c = b.obj("Pawn", class, 0);
    b.ptr(pawn_c + SUPER, actor);
    let f = b.field("ObjectProperty", "Pawn", 0x100, 8, pawn_c, 0);
    b.props(controller_c, &[f], 0x108);
    let character_c = b.obj("Character", class, 0);
    b.ptr(character_c + SUPER, pawn_c);
    let health = b.field("FloatProperty", "Health", 0x120, 4, 0, 0);
    b.ptr(health + P_FLAGS, 0x0100_0000); // CPF_SaveGame
    // BoolProperty: FieldSize 1, ByteOffset 1, ByteMask 0x04, FieldMask 0x04.
    let flag = b.field("BoolProperty", "bFlag", 0x124, 1, u64::from_le_bytes([1, 1, 4, 4, 0, 0, 0, 0]), 0);
    let count = b.field("IntProperty", "Count", 0x128, 4, 0, 0);
    b.props(character_c, &[health, flag, count], 0x130);

    // Instances: templates first, so skipping them is what makes the real instance win.
    let default_ge = b.obj("Default__GameEngine", game_engine_c, 0);
    let _template = b.obj("GameEngineTemplate", game_engine_c, default_ge);
    let game_engine = b.obj("GameEngine", game_engine_c, 0);
    let viewport = b.obj("GameViewportClient", gvc, game_engine);
    let world = b.obj("Level01", object, 0);
    let gi = b.obj("GameInstance", gi_c, game_engine);
    let lp = b.obj("LocalPlayer", lp_c, gi);
    let pc = b.obj("PlayerController", pc_c, world);
    let pawn = b.obj("Character", character_c, world);
    let players = b.alloc(8);
    b.ptr(players, lp);
    b.ptr(game_engine + 0x100, viewport);
    b.ptr(game_engine + 0x108, gi);
    b.ptr(viewport + 0x100, world);
    b.ptr(gi + 0x100, players);
    b.i32(gi + 0x108, 1);
    b.ptr(lp + 0x100, pc);
    b.ptr(pc + 0x100, pawn);
    b.mem.poke(pawn + 0x120, &100.0f32.to_le_bytes());
    b.mem.poke(pawn + 0x125, &[0x81]);
    b.i32(pawn + 0x128, 7);

    let (mem, image) = b.finish();
    let ue = UnrealEngine::attach(mem.clone() as SharedMemory, image).expect("attach");
    Game { mem, ue, actor, func, net_role, game_engine, world, pawn, default_actor }
}

#[test]
fn calibrates_layout() {
    let g = build();
    let l = g.ue.layout();
    assert_eq!(SUPER as i32, l.super_struct);
    assert_eq!(CHILDREN as i32, l.children);
    assert_eq!(CHILD_PROPS as i32, l.child_properties);
    assert_eq!(PROPS_SIZE as i32, l.properties_size);
    assert_eq!(F_NEXT as i32, l.ffield_next);
    assert_eq!(F_NAME as i32, l.ffield_name);
    assert_eq!(P_DIM as i32, l.prop_array_dim);
    assert_eq!(P_ELEM as i32, l.prop_element_size);
    assert_eq!(P_OFFSET as i32, l.prop_offset);
    assert_eq!(P_EXTRA as i32, l.prop_extra);
    assert_eq!(FUNC_NATIVE as i32, l.func_native);
    assert_eq!(CDO as i32, l.class_default_object);
    assert_eq!(ENUM_NAMES as i32, l.enum_names);
    assert!(l.enum_split_arrays);
    assert!(l.to_string().contains("FProperty: Dim=0x30 ElemSize=0x34 Offset=0x4C Extra=0x78"));
}

#[test]
fn reads_reflection() {
    let g = build();
    let ue = &g.ue;
    assert_eq!(g.actor, ue.find_struct("Actor"));
    assert_eq!(0, ue.find_struct("Nope"));
    let tr = ue.find_property("Transform", "Translation").unwrap();
    assert_eq!((32, 24), (tr.offset, tr.element_size));
    assert_eq!("StructProperty<Vector>", tr.type_text());
    let lps = ue.find_property("GameInstance", "LocalPlayers").unwrap();
    assert_eq!("ArrayProperty<ObjectProperty<LocalPlayer>>", lps.type_text());
    let flag = ue.find_property("Character", "bFlag").unwrap();
    assert_eq!((0x125, 0x04), (flag.offset, flag.bool_mask));
    assert!(ue.find_property("Character", "Health").unwrap().is_save_game());
    assert!(!flag.is_save_game());
    // Inherited: PlayerController -> Controller.Pawn.
    assert_eq!(0x100, ue.offset("PlayerController", "Pawn").unwrap());
    let err = ue.offset("Character", "Nope").unwrap_err();
    assert_eq!("Character.Nope not found in this game version.", err.to_string());

    let fns = ue.get_functions(g.actor);
    assert_eq!(1, fns.len());
    assert_eq!(("K2_Foo", g.func, IMAGE_BASE + TEXT_RVA as u64 + 0x40), (fns[0].name.as_str(), fns[0].address, fns[0].native));
    assert_eq!("Actor.K2_Foo", ue.path_of(g.func));

    let roles = ue.get_enum_names(g.net_role);
    assert_eq!(4, roles.len());
    assert_eq!(("ROLE_Authority".to_string(), 3), roles[3]);

    let s = ue.get_struct_by_name("Character").unwrap();
    assert_eq!(("Character", "Class", 0x130, 3), (s.name.as_str(), s.kind.as_str(), s.size, s.properties.len()));
}

#[test]
fn objects_and_local_player_chain() {
    let g = build();
    let ue = &g.ue;
    assert_eq!(g.game_engine, ue.game_engine()); // templates skipped
    assert_eq!(g.world, ue.world().unwrap());
    assert_eq!(g.pawn, ue.local_pawn().unwrap());
    assert_eq!("Character", ue.class_name_of(g.pawn));
    assert!(ue.is_a(g.pawn, "Actor"));
    assert!(!ue.is_a(g.pawn, "Controller"));
    let actors = ue.find_instances("Actor");
    assert!(actors.contains(&g.pawn));
    assert!(!actors.contains(&g.default_actor));
    assert_eq!(1, ue.find_instances("GameEngine").len());
}

#[test]
fn typed_access_checks_types() {
    let g = build();
    let ue = &g.ue;
    assert_eq!(100.0, ue.read::<f32>(g.pawn, "Character", "Health").unwrap());
    assert!(ue.write(g.pawn, "Character", "Health", 250.0f32).unwrap());
    assert_eq!(250.0, g.mem.read_f32(g.pawn + 0x120));
    assert_eq!(7, ue.read::<i32>(g.pawn, "Character", "Count").unwrap());
    assert_eq!(7, ue.read::<u32>(g.pawn, "Character", "Count").unwrap());
    let err = ue.read::<f64>(g.pawn, "Character", "Health").unwrap_err();
    assert_eq!("Character.Health is FloatProperty (4 bytes), not f64.", err.to_string());
    assert!(ue.read::<f32>(g.pawn, "Character", "Count").is_err());
    let transform = FIELDS + 0x18000; // a raw FTransform-shaped buffer: Translation at +32
    assert!(ue.write(transform, "Transform", "Translation", [1.0f64, 2.0, 3.0]).unwrap());
    assert_eq!([1.0, 2.0, 3.0], ue.read::<[f64; 3]>(transform, "Transform", "Translation").unwrap());
    assert_eq!(2.0, g.mem.read_f64(transform + 40));

    assert!(!ue.read_bool(g.pawn, "Character", "bFlag").unwrap());
    assert!(ue.write_bool(g.pawn, "Character", "bFlag", true).unwrap());
    assert_eq!(0x85, g.mem.read_u8(g.pawn + 0x125)); // other bits kept
    assert!(ue.read_bool(g.pawn, "Character", "bFlag").unwrap());
    assert!(ue.write_bool(g.pawn, "Character", "bFlag", false).unwrap());
    assert_eq!(0x81, g.mem.read_u8(g.pawn + 0x125));
    assert_eq!("Character.Nope not found.", ue.read_bool(g.pawn, "Character", "Nope").unwrap_err().to_string());

    // Null objects short-circuit before the property lookup, as in C#.
    assert_eq!(0, ue.read_object(0, "Nope", "Nope").unwrap());
    assert!(!ue.write(0, "Nope", "Nope", 1.0f32).unwrap());
}
