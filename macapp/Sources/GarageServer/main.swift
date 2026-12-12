import AppKit

// Garage Server: no window, no Dock icon (LSUIElement), no menu yet. It keeps Garage's database up
// for whoever needs it (docs/plans/garage-server.md).
MainActor.assumeIsolated {
    let delegate = GarageServerDelegate()
    NSApplication.shared.delegate = delegate
    NSApplication.shared.setActivationPolicy(.prohibited)
    NSApplication.shared.run()
    withExtendedLifetime(delegate) {}
}
