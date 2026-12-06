using System.Windows;
using System.Windows.Threading;

namespace G2.Trainer;

public partial class App : Application
{
    private void OnDispatcherUnhandledException(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        MessageBox.Show(e.Exception.ToString(), "Grounded 2 Trainer - unexpected error", MessageBoxButton.OK, MessageBoxImage.Error);
        e.Handled = true;
        // Failed before the window came up (e.g. in the CheatHost constructor): nothing to keep running.
        if (MainWindow is not { IsLoaded: true }) Shutdown(1);
    }
}
