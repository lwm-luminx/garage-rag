import Foundation

/// Where Garage.app is, from any bundle inside it. The vendored Postgres, the schema and
/// postgresql.conf are Garage.app's resources, but the code that needs them may run in a bundle
/// nested in it: Garage Server (`Contents/Library/LoginItems`), the launchers (`Contents/Helpers`)
/// or an XPC service (`Contents/XPCServices`). Each of those has its own `Bundle.main`.
public enum GarageBundleLocation {
    /// The outermost `.app` among `bundleURL` and the folders above it, or `bundleURL` itself when
    /// no `.app` contains it (a test bundle, a bare tool).
    public static func outermostApp(containing bundleURL: URL) -> URL {
        var outermost: URL?
        var current = bundleURL.standardizedFileURL
        while current.pathComponents.count > 1 {
            if current.pathExtension == "app" {
                outermost = current
            }
            current = current.deletingLastPathComponent()
        }
        return outermost ?? bundleURL.standardizedFileURL
    }

    /// Garage.app's `Contents/Resources`, or the running bundle's own resources outside an app.
    public static func resources(of bundle: Bundle = .main) -> URL {
        let app = outermostApp(containing: bundle.bundleURL)
        guard app.pathExtension == "app" else {
            return bundle.resourceURL ?? bundle.bundleURL
        }
        return app.appendingPathComponent("Contents/Resources", isDirectory: true)
    }
}
