import Foundation
import GarageXPCKit
import OSLog

private let logger = Logger(subsystem: "me.rickmark.garage-rag", category: "PostgresCluster")

/// Runs an existing cluster for a process without a window: Garage Server
/// (docs/plans/garage-server.md). Garage.app's PostgresService stays the one that creates a cluster,
/// migrates it and resets it; this only starts the cluster it made, with the same command line
/// (`GarageClusterLayout`), and stops it.
///
/// It never signals a postmaster it did not start. When another one already serves the cluster
/// (Garage.app's, while the hand-over to Garage Server is not done), `start()` reports `.adopted` and
/// leaves it be.
public final class PostgresCluster: @unchecked Sendable {
    public enum Outcome: Equatable, Sendable {
        /// This process started the server, which accepts connections.
        case started(pid: Int32)
        /// Another process's server already serves the cluster.
        case adopted(pid: Int32)
    }

    public enum Failure: LocalizedError, Equatable {
        /// No cluster yet: Garage.app's setup creates it.
        case noCluster(String)
        /// The password is not in a keychain this process can read.
        case noPassword
        case launchFailed(String)
        case exitedDuringStartup(Int32)
        case notReady(TimeInterval)

        public var errorDescription: String? {
            switch self {
            case .noCluster(let path):
                return "There is no Garage database in \(path) yet. Open Garage once to set it up."
            case .noPassword:
                return "The database password is not in a keychain Garage Server can read. Open Garage once."
            case .launchFailed(let reason):
                return "Postgres could not be started: \(reason)"
            case .exitedDuringStartup(let status):
                return "Postgres exited while starting (exit status \(status))."
            case .notReady(let seconds):
                return "Postgres did not accept connections within \(Int(seconds))s."
            }
        }
    }

    public let layout: GarageClusterLayout
    public let port: Int
    public let socketDirectory: String?
    /// Whether the cluster's password is somewhere this process can read it (the App Group keychain).
    private let hasPassword: @Sendable () -> Bool
    /// How long `start()` waits for the server to accept connections.
    public var readyTimeout: TimeInterval = 30
    /// Called once when the server this instance started exits without `stop()` asking it to.
    public var onUnexpectedExit: (@Sendable (Int32) -> Void)?

    private let lock = NSLock()
    private var process: Process?
    private var stopping = false

    public init(
        layout: GarageClusterLayout = GarageClusterLayout(),
        port: Int = GaragePostgresEndpoint.port,
        socketDirectory: String? = GaragePostgresEndpoint.socketDirectory,
        hasPassword: @escaping @Sendable () -> Bool = { (try? GaragePostgresEndpoint.readPassword()) != nil }
    ) {
        self.layout = layout
        self.port = port
        self.socketDirectory = socketDirectory
        self.hasPassword = hasPassword
    }

    /// The pid of the server this instance started, while it runs.
    public var startedPID: Int32? {
        lock.withLock { process?.isRunning == true ? process?.processIdentifier : nil }
    }

    /// Starts the cluster, or adopts the server already serving it. Blocks until it accepts
    /// connections; call it off the main thread.
    public func start() throws -> Outcome {
        if let pid = startedPID {
            return .started(pid: pid)
        }
        guard layout.clusterExists() else { throw Failure.noCluster(layout.pgData.path) }
        if let pid = layout.runningPostmaster() {
            logger.info("Postgres \(pid, privacy: .public) already serves the cluster; leaving it be")
            return .adopted(pid: pid)
        }
        // A pid file whose process is gone or is no postgres is stale: Postgres would refuse to start.
        try? FileManager.default.removeItem(at: layout.postmasterPIDFile)
        guard hasPassword() else { throw Failure.noPassword }

        if let socketDirectory {
            _ = try GarageSockets.ensureDirectory(URL(fileURLWithPath: socketDirectory, isDirectory: true))
        }
        try FileManager.default.createDirectory(at: layout.logs, withIntermediateDirectories: true)
        let logURL = layout.logs.appendingPathComponent(Self.logFileName)
        if !FileManager.default.fileExists(atPath: logURL.path) {
            FileManager.default.createFile(atPath: logURL.path, contents: nil, attributes: [.posixPermissions: 0o600])
        }
        let log = try FileHandle(forWritingTo: logURL)
        log.seekToEndOfFile()

        let process = Process()
        process.executableURL = layout.tool("postgres")
        process.arguments = GarageClusterLayout.serverArguments(
            pgData: layout.pgData,
            port: port,
            socketDirectory: socketDirectory,
            preload: layout.bundledPreloadLibraries(),
            configFile: layout.configFile()
        )
        process.environment = GarageClusterLayout.runtimeEnvironment(libraryDirectory: layout.postgresLib)
        process.standardOutput = log
        process.standardError = log
        process.terminationHandler = { [weak self] finished in
            try? log.close()
            self?.serverExited(finished)
        }
        do {
            try process.run()
        } catch {
            throw Failure.launchFailed(error.localizedDescription)
        }
        lock.withLock {
            self.process = process
            self.stopping = false
        }
        let pid = process.processIdentifier
        logger.info("Started postgres \(pid, privacy: .public)")

        let deadline = Date().addingTimeInterval(readyTimeout)
        while Date() < deadline {
            guard process.isRunning else { throw Failure.exitedDuringStartup(process.terminationStatus) }
            if isReady(pid: pid) {
                return .started(pid: pid)
            }
            usleep(200_000)
        }
        stop()
        throw Failure.notReady(readyTimeout)
    }

    /// Whether the postmaster `pid` says it is ready and its socket (or port) accepts a connection.
    private func isReady(pid: Int32) -> Bool {
        guard let data = FileManager.default.contents(atPath: layout.postmasterPIDFile.path),
              let content = String(data: data, encoding: .utf8),
              GarageClusterLayout.postmasterPIDFileShowsReady(content, pid: pid) else { return false }
        return isAcceptingConnections()
    }

    /// A connection to this cluster's socket (libpq names it `.s.PGSQL.<port>`), or its loopback port.
    public func isAcceptingConnections() -> Bool {
        guard let socketDirectory else { return GaragePostgresEndpoint.isAcceptingConnections() }
        let path = URL(fileURLWithPath: socketDirectory).appendingPathComponent(".s.PGSQL.\(port)").path
        return GarageSockets.isAcceptingConnections(at: path)
    }

    /// Fast shutdown (SIGINT) of the server this instance started, waiting up to `timeout` for its
    /// shutdown checkpoint before SIGKILL. SIGTERM's smart shutdown would wait on every client's
    /// pooled connections. Does nothing to a server it adopted.
    public func stop(timeout: TimeInterval = 10) {
        let running: Process? = lock.withLock {
            stopping = true
            return process?.isRunning == true ? process : nil
        }
        guard let running else { return }
        kill(running.processIdentifier, SIGINT)
        let deadline = Date().addingTimeInterval(timeout)
        while running.isRunning, Date() < deadline {
            usleep(100_000)
        }
        if running.isRunning {
            logger.error("Postgres did not stop within \(Int(timeout), privacy: .public)s; killing it")
            kill(running.processIdentifier, SIGKILL)
            running.waitUntilExit()
        }
    }

    private func serverExited(_ finished: Process) {
        let unexpected: Bool = lock.withLock {
            guard process === finished else { return false }
            process = nil
            return !stopping
        }
        guard unexpected else { return }
        logger.error("Postgres exited unexpectedly (status \(finished.terminationStatus, privacy: .public))")
        onUnexpectedExit?(finished.terminationStatus)
    }

    /// Garage Server's postgres output, in the data folder's `logs`.
    public static let logFileName = "postgres-server.log"
}
