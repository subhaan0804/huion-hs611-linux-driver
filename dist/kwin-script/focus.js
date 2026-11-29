// Tells Inkdeck which app has focus, so that profiles can follow it. Only the app's ID is
// sent. The daemon loads this script when it starts and unloads it when it stops.
function report(window) {
    const appId = window ? String(window.desktopFileName || window.resourceClass || "") : "";
    callDBus(
        "io.github.inkdeck.Daemon",
        "/io/github/inkdeck/Daemon",
        "io.github.inkdeck.Daemon",
        "FocusChanged",
        appId
    );
}

workspace.windowActivated.connect(report);
report(workspace.activeWindow);
