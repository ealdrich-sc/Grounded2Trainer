using System.ComponentModel;
using System.Globalization;
using System.Media;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using G2.Cheats;

namespace G2.Trainer;

public partial class MainWindow : Window
{
    private const int VkShift = 0x10;
    private const int VkControl = 0x11;
    private const int VkMenu = 0x12;
    private const int VkHome = 0x24;

    private readonly CheatHost _host;
    private readonly List<RowViewModel> _rows = new();
    private readonly Dictionary<Hotkey, RowViewModel> _hotkeys = new();
    private readonly HashSet<int> _hotkeyVks = new();
    private readonly HashSet<int> _held = new();
    /// <summary>Last (status, message) seen per action row by <see cref="ReportActionProgress"/>; UI thread only.</summary>
    private readonly Dictionary<RowViewModel, (CheatStatus Status, string? Message)> _actionState = new();
    private readonly KeyboardHook? _hook;
    private readonly object _queueLock = new();
    private Task _hostQueue = Task.CompletedTask;
    private int _refreshPending;
    private volatile bool _closing;
    private bool _hotkeysEnabled = true;

    public MainWindow()
    {
        InitializeComponent();

        _host = new CheatHost();
        BuildRows();

        try
        {
            _hook = new KeyboardHook();
            _hook.Key += OnGlobalKey;
        }
        catch (Exception ex)
        {
            ShowMessage("Global hotkeys unavailable: " + ex.Message, error: true);
        }
        UpdateHotkeyStateText();

        _host.Changed += OnHostChanged;
        Refresh();
        _host.Start();
    }

    // ---------------------------------------------------------------- layout

    private void BuildRows()
    {
        foreach (int column in new[] { 0, 1 })
        {
            var entries = _host.Entries.Where(e => e.Definition.Column == column).ToList();
            // Start of the trailing run of Action rows (e.g. Save Location / Teleport / Undo Teleport).
            int actionRunStart = entries.Count;
            while (actionRunStart > 0 && entries[actionRunStart - 1].Definition.Kind == CheatKind.Action) actionRunStart--;

            var rows = new List<RowViewModel>();
            HotkeyModifier? previous = null;
            for (int i = 0; i < entries.Count; i++)
            {
                var entry = entries[i];
                Hotkey? hotkey = Hotkey.TryParse(entry.Definition.Hotkey, out var parsed) ? parsed : null;
                var modifier = hotkey?.Modifier;
                bool gap = i > 0 && (modifier != previous || i == actionRunStart);
                previous = modifier;

                var row = new RowViewModel(entry, gap);
                rows.Add(row);
                _rows.Add(row);

                if (hotkey is { } h)
                {
                    if (_hotkeys.TryAdd(h, row)) _hotkeyVks.Add(h.VirtualKey);
                    else ShowMessage($"Hotkey {h} is assigned twice; '{entry.Definition.Name}' has no hotkey.", error: true);
                }
                else ShowMessage($"Unrecognised hotkey '{entry.Definition.Hotkey}' for '{entry.Definition.Name}'.", error: true);
            }
            (column == 0 ? LeftColumn : RightColumn).ItemsSource = rows;
        }
    }

    // ---------------------------------------------------------------- host state

    /// <summary>Raised on a background thread; coalesce into one UI refresh.</summary>
    private void OnHostChanged()
    {
        if (_closing) return;
        if (Interlocked.Exchange(ref _refreshPending, 1) == 0)
            Dispatcher.BeginInvoke(() =>
            {
                Interlocked.Exchange(ref _refreshPending, 0);
                if (!_closing) Refresh();
            });
    }

    private void Refresh()
    {
        foreach (var row in _rows)
        {
            if (row.IsAction) ReportActionProgress(row);
            row.Refresh();
        }

        bool attached = _host.IsAttached;
        string status = _host.StatusText;
        ProcessNameText.Text = attached && !string.IsNullOrEmpty(_host.ProcessName) ? _host.ProcessName : "-";
        ProcessIdText.Text = attached && _host.ProcessId != 0 ? _host.ProcessId.ToString(CultureInfo.InvariantCulture) : "-";
        StatusText.Text = status;
        StatusDot.Fill = (Brush)FindResource(attached ? "AccentBrush"
            : status.StartsWith("Attach failed", StringComparison.OrdinalIgnoreCase) ? "ErrorBrush" : "DimTextBrush");

        if (attached)
        {
            int on = _rows.Count(r => r.Status == CheatStatus.On);
            int available = _rows.Count(r => r.Status != CheatStatus.Unavailable);
            int errors = _rows.Count(r => r.Status == CheatStatus.Error);
            SummaryText.Text = $"{on} on\n{available} of {_rows.Count} available" + (errors > 0 ? $"\n{errors} with errors" : "");
        }
        else SummaryText.Text = $"{_rows.Count} options\nStart the game to use them";
    }

    /// <summary>
    /// Multi-step actions (e.g. Teleport to Waypoint) keep running on the host after APPLY returns: show their progress in the
    /// footer while they run (status On) and their result or error when they finish. Called before the row takes the new state.
    /// </summary>
    private void ReportActionProgress(RowViewModel row)
    {
        var entry = row.Entry;
        var (was, wasMessage) = _actionState.TryGetValue(row, out var s) ? s : (row.Status, null);
        var (status, message) = (entry.Status, entry.Message);
        _actionState[row] = (status, message);
        if (status == was && message == wasMessage) return;
        if (status == CheatStatus.On && message != null) ShowMessage($"{row.Name}: {message}", error: false);
        else if (was == CheatStatus.On && status == CheatStatus.Off)
            Feedback(Sound.Action, $"{row.Name}: {message ?? "done."}");
        else if (was == CheatStatus.On && status == CheatStatus.Error)
            Feedback(Sound.Fail, $"{row.Name} failed: {message}", error: true);
    }

    /// <summary>
    /// Runs host calls one at a time off the UI thread: the host holds its lock while attaching, which can take a while,
    /// and the keyboard hook callback must never block.
    /// </summary>
    private void RunOnHost(Action action)
    {
        lock (_queueLock)
            _hostQueue = _hostQueue.ContinueWith(_ =>
            {
                if (_closing) return;
                try { action(); }
                catch (Exception ex) { Feedback(Sound.Fail, "Error: " + ex.Message, error: true); }
            }, TaskScheduler.Default);
    }

    private enum Sound { On, Off, Action, Fail }

    private void Feedback(Sound sound, string message, bool error = false)
    {
        try
        {
            (sound switch
            {
                Sound.On => SystemSounds.Asterisk,
                Sound.Off => SystemSounds.Beep,
                Sound.Action => SystemSounds.Exclamation,
                _ => SystemSounds.Hand,
            }).Play();
        }
        catch { /* sound is a nicety */ }
        ShowMessage(message, error);
    }

    private void ShowMessage(string message, bool error)
    {
        if (!Dispatcher.CheckAccess()) { Dispatcher.BeginInvoke(() => ShowMessage(message, error)); return; }
        MessageText.Text = $"{DateTime.Now:HH:mm:ss}  {message}";
        MessageText.Foreground = (Brush)FindResource(error ? "ErrorBrush" : "DimTextBrush");
        MessageText.ToolTip = message;
    }

    /// <summary>Toggle or trigger a row, from a click or a hotkey.</summary>
    private void Activate(RowViewModel row)
    {
        var entry = row.Entry;
        var def = entry.Definition;
        RunOnHost(() =>
        {
            if (!_host.IsAttached) { Feedback(Sound.Fail, $"{def.Name}: game not attached ({_host.StatusText})."); return; }
            if (entry.Status == CheatStatus.Unavailable) { Feedback(Sound.Fail, $"{def.Name}: unavailable - {entry.Message}", error: true); return; }
            if (entry.Status == CheatStatus.Waiting) { Feedback(Sound.Fail, $"{def.Name}: not ready yet."); return; }

            if (def.Kind == CheatKind.Action)
            {
                _host.Trigger(def.Id);
                if (entry.Status == CheatStatus.Error) Feedback(Sound.Fail, $"{def.Name} failed: {entry.Message}", error: true);
                // Multi-step action still running (or already running): progress and result follow from Refresh.
                else if (entry.Status == CheatStatus.On) Feedback(Sound.Action, $"{def.Name}: {entry.Message}");
                else if (entry.Message != null) Feedback(Sound.Action, $"{def.Name}: {entry.Message}");
                else Feedback(Sound.Action, $"{def.Name} applied" + (def.DefaultValue != null ? $" ({RowViewModel.Format(entry.Value)})." : "."));
            }
            else
            {
                _host.Toggle(def.Id);
                switch (entry.Status)
                {
                    case CheatStatus.On: Feedback(Sound.On, $"{def.Name} ON."); break;
                    case CheatStatus.Off: Feedback(Sound.Off, $"{def.Name} OFF."); break;
                    case CheatStatus.Error: Feedback(Sound.Fail, $"{def.Name} failed: {entry.Message}", error: true); break;
                    default: Feedback(Sound.Fail, $"{def.Name}: {entry.Status} {entry.Message}".TrimEnd(), error: true); break;
                }
            }
        });
    }

    private void SetValue(RowViewModel row, double value)
    {
        var def = row.Definition;
        RunOnHost(() =>
        {
            _host.SetValue(def.Id, value);
            double actual = row.Entry.Value;
            if (actual != value)
                ShowMessage($"{def.Name}: {RowViewModel.Format(value)} is out of range, set to {RowViewModel.Format(actual)} " +
                            $"(allowed {RowViewModel.Format(def.Min)} to {RowViewModel.Format(def.Max)}).", error: true);
        });
    }

    // ---------------------------------------------------------------- hotkeys

    /// <summary>Called on the UI thread from the low-level hook. Must return fast; never swallows the key.</summary>
    private void OnGlobalKey(int vk, bool extended, bool down)
    {
        if (_closing) return;
        int key = Hotkey.NormalizeNumpad(vk, extended);
        if (!down) { _held.Remove(key); return; }
        bool repeat = !_held.Add(key);

        bool ctrl = KeyboardHook.IsDown(VkControl);
        bool alt = KeyboardHook.IsDown(VkMenu);
        bool shift = KeyboardHook.IsDown(VkShift);

        if (vk == VkHome && ctrl && shift && !alt)
        {
            if (repeat) return;
            _hotkeysEnabled = !_hotkeysEnabled;
            UpdateHotkeyStateText();
            Feedback(_hotkeysEnabled ? Sound.On : Sound.Off, _hotkeysEnabled ? "Hotkeys enabled." : "Hotkeys disabled.");
            return;
        }

        if (!_hotkeysEnabled || repeat || !_hotkeyVks.Contains(key)) return;
        // Typing a number into one of our own value boxes must not fire hotkeys.
        if (IsActive && Keyboard.FocusedElement is TextBox) return;

        HotkeyModifier modifier;
        if (ctrl && alt) return;
        else if (ctrl) modifier = HotkeyModifier.Ctrl;
        else if (alt) modifier = HotkeyModifier.Alt;
        else modifier = HotkeyModifier.None;

        if (_hotkeys.TryGetValue(new Hotkey(modifier, key), out var row)) Activate(row);
    }

    private void UpdateHotkeyStateText()
    {
        if (_hook == null) { HotkeyStateText.Text = "Hotkeys unavailable (keyboard hook could not be installed)"; return; }
        HotkeyStateText.Text = _hotkeysEnabled
            ? "Hotkeys ON  -  Press Ctrl+Shift+Home to disable hotkeys"
            : "Hotkeys OFF  -  Press Ctrl+Shift+Home to enable hotkeys";
        HotkeyStateText.Foreground = (Brush)FindResource(_hotkeysEnabled ? "DimTextBrush" : "ErrorBrush");
    }

    // ---------------------------------------------------------------- row events

    private static RowViewModel RowOf(object sender) => (RowViewModel)((FrameworkElement)sender).DataContext;

    private void Toggle_Click(object sender, RoutedEventArgs e)
    {
        Keyboard.ClearFocus(); // commits a value box that is being edited, before the toggle runs
        Activate(RowOf(sender));
    }

    private void Apply_Click(object sender, RoutedEventArgs e)
    {
        Keyboard.ClearFocus();
        Activate(RowOf(sender));
    }

    private void StepDown_Click(object sender, RoutedEventArgs e) => Step(RowOf(sender), -1);
    private void StepUp_Click(object sender, RoutedEventArgs e) => Step(RowOf(sender), +1);

    private void Step(RowViewModel row, int direction)
    {
        var def = row.Definition;
        double step = def.Step ?? 1;
        double current = RowViewModel.TryParse(row.ValueText, out var typed) ? typed : row.Value;
        double next = Math.Clamp(Math.Round(current + direction * step, 6), def.Min, def.Max);
        row.ValueText = RowViewModel.Format(next);
        SetValue(row, next);
    }

    private void ValueBox_PreviewTextInput(object sender, TextCompositionEventArgs e)
    {
        if (!e.Text.All(c => char.IsAsciiDigit(c) || c is '.' or ',' or '-'))
        {
            e.Handled = true;
            ShowMessage($"{RowOf(sender).Name}: only numbers are allowed.", error: true);
        }
    }

    private void ValueBox_Pasting(object sender, DataObjectPastingEventArgs e)
    {
        if (e.DataObject.GetData(DataFormats.UnicodeText) is not string text || !RowViewModel.TryParse(text, out _))
        {
            e.CancelCommand();
            ShowMessage($"{RowOf(sender).Name}: pasted text is not a number.", error: true);
        }
    }

    private void ValueBox_PreviewKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key is Key.Enter or Key.Return)
        {
            Keyboard.ClearFocus(); // LostKeyboardFocus commits
            e.Handled = true;
        }
        else if (e.Key == Key.Escape)
        {
            RowOf(sender).ResetText();
            Keyboard.ClearFocus();
            e.Handled = true;
        }
    }

    private void ValueBox_GotKeyboardFocus(object sender, KeyboardFocusChangedEventArgs e)
    {
        RowOf(sender).IsEditing = true;
        ((TextBox)sender).SelectAll();
    }

    private void ValueBox_LostKeyboardFocus(object sender, KeyboardFocusChangedEventArgs e)
    {
        var row = RowOf(sender);
        row.IsEditing = false;
        if (_closing) return;
        if (!RowViewModel.TryParse(row.ValueText, out var value))
        {
            ShowMessage($"{row.Name}: '{row.ValueText}' is not a number; kept {RowViewModel.Format(row.Value)}.", error: true);
            row.ResetText();
            return;
        }
        SetValue(row, value);
    }

    // ---------------------------------------------------------------- window

    private void TitleBar_MouseLeftButtonDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ButtonState == MouseButtonState.Pressed) DragMove();
    }

    private void Minimize_Click(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;
    private void Close_Click(object sender, RoutedEventArgs e) => Close();

    protected override void OnClosing(CancelEventArgs e)
    {
        Keyboard.ClearFocus(); // commit any pending edit before shutting down
        base.OnClosing(e);
    }

    protected override void OnClosed(EventArgs e)
    {
        _closing = true;
        _hook?.Dispose();
        _host.Changed -= OnHostChanged;
        Task pending;
        lock (_queueLock) pending = _hostQueue;
        try { pending.Wait(TimeSpan.FromSeconds(3)); } catch { /* errors were already reported */ }
        _host.Dispose(); // switches everything off and restores the game's code
        base.OnClosed(e);
    }
}
