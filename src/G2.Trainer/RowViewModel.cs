using System.ComponentModel;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Windows;
using G2.Cheats;

namespace G2.Trainer;

/// <summary>One option row. Mirrors a <see cref="CheatEntry"/>; refreshed on the UI thread from <see cref="Refresh"/>.</summary>
public sealed class RowViewModel : INotifyPropertyChanged
{
    private CheatStatus _status = CheatStatus.Waiting;
    private string? _message;
    private double _value;
    private string _valueText = "";

    public RowViewModel(CheatEntry entry, bool gapBefore)
    {
        Entry = entry;
        GapBefore = gapBefore;
        _value = entry.Value;
        _valueText = Format(entry.Value);
        Refresh();
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public CheatEntry Entry { get; }
    public CheatDefinition Definition => Entry.Definition;
    public string Id => Definition.Id;
    public string Name => Definition.Name;
    public string HotkeyText => Definition.Hotkey;
    public string? Note => Definition.Note;
    public bool GapBefore { get; }
    public Thickness RowMargin => new(0, GapBefore ? 16 : 0, 0, 0);

    public bool IsAction => Definition.Kind == CheatKind.Action;
    public Visibility ToggleVisibility => IsAction ? Visibility.Collapsed : Visibility.Visible;
    public Visibility ApplyVisibility => IsAction ? Visibility.Visible : Visibility.Collapsed;
    public Visibility NoteVisibility => Note != null ? Visibility.Visible : Visibility.Collapsed;
    public Visibility ValueVisibility => Definition.DefaultValue != null ? Visibility.Visible : Visibility.Collapsed;
    public Visibility StepVisibility => Definition.Step != null ? Visibility.Visible : Visibility.Collapsed;

    public CheatStatus Status => _status;
    public bool IsOn => _status == CheatStatus.On;
    public bool IsError => _status == CheatStatus.Error;
    public double RowOpacity => _status is CheatStatus.Waiting or CheatStatus.Unavailable ? 0.45 : 1.0;
    /// <summary>Toggle / APPLY clickable: only once attached and the option is usable.</summary>
    public bool CanActivate => _status is CheatStatus.Off or CheatStatus.On or CheatStatus.Error;
    /// <summary>Values can be edited before the game is attached (the host keeps them), but not for unavailable options.</summary>
    public bool CanEditValue => _status != CheatStatus.Unavailable;
    public string? RowToolTip => _status is CheatStatus.Unavailable or CheatStatus.Error ? (_message ?? _status.ToString()) : null;

    /// <summary>Value as last reported by the host (clamped).</summary>
    public double Value => _value;

    /// <summary>Text box contents. Not overwritten by <see cref="Refresh"/> while <see cref="IsEditing"/>.</summary>
    public string ValueText
    {
        get => _valueText;
        set { if (_valueText != value) { _valueText = value; OnPropertyChanged(); } }
    }

    public bool IsEditing { get; set; }

    public void Refresh()
    {
        var status = Entry.Status;
        var message = Entry.Message;
        var value = Entry.Value;

        if (status != _status || message != _message)
        {
            _status = status;
            _message = message;
            OnPropertyChanged(nameof(Status));
            OnPropertyChanged(nameof(IsOn));
            OnPropertyChanged(nameof(IsError));
            OnPropertyChanged(nameof(RowOpacity));
            OnPropertyChanged(nameof(CanActivate));
            OnPropertyChanged(nameof(CanEditValue));
            OnPropertyChanged(nameof(RowToolTip));
        }
        _value = value;
        if (!IsEditing) ValueText = Format(value);
    }

    /// <summary>Restores the text box to the host's value (after rejected input).</summary>
    public void ResetText() => ValueText = Format(_value);

    public static string Format(double value) => value.ToString("0.######", CultureInfo.InvariantCulture);

    public static bool TryParse(string? text, out double value)
    {
        value = 0;
        if (string.IsNullOrWhiteSpace(text)) return false;
        return double.TryParse(text.Trim().Replace(',', '.'), NumberStyles.Float, CultureInfo.InvariantCulture, out value)
            && double.IsFinite(value);
    }

    private void OnPropertyChanged([CallerMemberName] string? name = null) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}
