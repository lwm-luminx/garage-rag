import Foundation

/// Garage Server's names, for the server itself and for whoever opens or stops it
/// (docs/plans/garage-server.md).
public enum GarageServerIdentity {
    public static let bundleIdentifier = "me.rickmark.garage-rag.server"
    /// Where it sits inside Garage.app.
    public static let bundlePath = "Contents/Library/LoginItems/Garage Server.app"
    /// Posted (with no user info, which a sandboxed sender may not attach) to stop the server.
    /// `garage quit` posts `GarageAppLaunch.quitNotification`, which quits the window app only.
    public static let quitNotification = "me.rickmark.garage-rag.server.quit"
}

/// When Garage Server starts the database again after it died on its own: up to `limit` times in
/// `window`, so a cluster that cannot stay up does not spin, and the server gives up and quits.
public struct GarageRestartPolicy: Sendable, Equatable {
    public let limit: Int
    public let window: TimeInterval
    public private(set) var restarts: [Date] = []

    public init(limit: Int = 3, window: TimeInterval = 5 * 60) {
        self.limit = limit
        self.window = window
    }

    /// Records a restart at `now` and returns true, or returns false when `limit` restarts already
    /// happened within `window` of it.
    public mutating func allowsRestart(at now: Date = Date()) -> Bool {
        restarts.removeAll { now.timeIntervalSince($0) > window }
        guard restarts.count < limit else { return false }
        restarts.append(now)
        return true
    }
}
