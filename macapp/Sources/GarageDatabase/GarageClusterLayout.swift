import Foundation
import GarageXPCKit

/// The cluster's files and the server's command line, shared by Garage.app's PostgresService and
/// Garage Server so both start the same server the same way.
public struct GarageClusterLayout: Sendable, Equatable {
    /// The data folder (`GarageAppGroup.dataDirectory`), which holds `pgdata` and `logs`.
    public let dataDirectory: URL
    /// Garage.app's `Contents/Resources`, which holds `postgres/` and `postgresql.conf`.
    public let resources: URL

    public init(
        dataDirectory: URL = GarageAppGroup.dataDirectory,
        resources: URL = GarageBundleLocation.resources()
    ) {
        self.dataDirectory = dataDirectory
        self.resources = resources
    }

    public var pgData: URL { dataDirectory.appendingPathComponent("pgdata", isDirectory: true) }
    public var logs: URL { dataDirectory.appendingPathComponent("logs", isDirectory: true) }
    public var postmasterPIDFile: URL { pgData.appendingPathComponent("postmaster.pid") }
    public var postgresBin: URL { resources.appendingPathComponent("postgres/bin", isDirectory: true) }
    public var postgresLib: URL { resources.appendingPathComponent("postgres/lib", isDirectory: true) }
    public var postgresShare: URL { resources.appendingPathComponent("postgres/share", isDirectory: true) }

    public func tool(_ name: String) -> URL {
        postgresBin.appendingPathComponent(name)
    }

    /// Whether initdb has made the cluster.
    public func clusterExists(fileManager: FileManager = .default) -> Bool {
        fileManager.fileExists(atPath: pgData.appendingPathComponent("PG_VERSION").path)
    }

    /// The bundled postgresql.conf: Garage.app's `Resources/postgresql.conf`, else
    /// `Resources/postgres/postgresql.conf`; nil when the bundle has neither.
    public func configFile(fileManager: FileManager = .default) -> URL? {
        let candidates = [
            resources.appendingPathComponent("postgresql.conf"),
            resources.appendingPathComponent("postgres/postgresql.conf"),
        ]
        return candidates.first { fileManager.fileExists(atPath: $0.path) }
    }

    /// The libraries in `GarageClusterLayout.preloadedLibraries` the bundle has.
    public func bundledPreloadLibraries(fileManager: FileManager = .default) -> [String] {
        Self.sharedPreloadLibraries { name in
            fileManager.fileExists(atPath: postgresLib.appendingPathComponent("\(name).dylib").path)
        }
    }

    // MARK: - The server's command line

    /// Every loadable module the backends use, preloaded so the postmaster opens each once and the
    /// backends inherit it through fork instead of each dlopen-ing it.
    public static let preloadedLibraries = ["vector", "pg_trgm", "age", "plpgsql", "dict_snowball"]

    /// `preloadedLibraries` that `isBundled` says exist: a missing preload stops the server.
    public static func sharedPreloadLibraries(isBundled: (String) -> Bool) -> [String] {
        preloadedLibraries.filter(isBundled)
    }

    /// A value for `-c name=value` that may hold spaces or commas: double-quoted, inner quotes doubled.
    public static func quotedSetting(_ value: String) -> String {
        "\"" + value.replacingOccurrences(of: "\"", with: "\"\"") + "\""
    }

    /// Where the server listens: the owner-only socket folder, or loopback TCP when the socket's
    /// path is too long to bind (`GarageSockets`).
    public static func listenArguments(socketDirectory: String?) -> [String] {
        if let socketDirectory {
            return [
                "-c", "listen_addresses=",
                "-c", "unix_socket_directories=\(quotedSetting(socketDirectory))",
                "-c", "unix_socket_permissions=0700",
            ]
        }
        return ["-c", "listen_addresses=localhost", "-c", "unix_socket_directories="]
    }

    /// The `postgres` command line, after `postgres` itself.
    public static func serverArguments(
        pgData: URL,
        port: Int,
        socketDirectory: String?,
        preload: [String],
        configFile: URL?
    ) -> [String] {
        var arguments = [
            "-D", pgData.path,
            "-p", String(port),
            "-c", "logging_collector=off",
            "-c", "log_line_prefix=%m [%p] ",
            "-c", "shared_memory_type=mmap",
            "-c", "dynamic_shared_memory_type=mmap",
        ] + listenArguments(socketDirectory: socketDirectory)
        // Passed here rather than in postgresql.conf so clusters an older build initialized get it too.
        if !preload.isEmpty {
            arguments += ["-c", "shared_preload_libraries=\(preload.joined(separator: ","))"]
        }
        // Apache AGE hooks the parser, and create_graph resolves its operator classes through
        // search_path. ag_catalog goes last so Garage's own unqualified names still land in public.
        if preload.contains("age") {
            arguments += ["-c", "search_path=\"$user\", public, ag_catalog"]
        }
        if let configFile {
            arguments += ["--config-file=\(configFile.path)"]
        }
        return arguments
    }

    /// The environment the vendored tools need: their own dylibs, and `LC_ALL=C`, without which
    /// the postmaster fails at start with "postmaster became multithreaded during startup".
    public static func runtimeEnvironment(
        base: [String: String] = ProcessInfo.processInfo.environment,
        libraryDirectory: URL,
        password: String? = nil
    ) -> [String: String] {
        var environment = base
        environment["DYLD_LIBRARY_PATH"] = libraryDirectory.path
        environment["LC_ALL"] = "C"
        if let password {
            environment["PGPASSWORD"] = password
        }
        return environment
    }

    // MARK: - postmaster.pid

    /// Whether a postmaster.pid's text says the postmaster `pid` accepts connections: its first line
    /// is the pid, and its eighth the status Postgres keeps there ("starting", "stopping", "ready",
    /// "standby"; padded with spaces).
    public static func postmasterPIDFileShowsReady(_ content: String, pid: Int32) -> Bool {
        let lines = content.split(separator: "\n", omittingEmptySubsequences: false)
        guard lines.count >= 8,
              Int32(lines[0].trimmingCharacters(in: .whitespaces)) == pid else { return false }
        return lines[7].trimmingCharacters(in: .whitespaces) == "ready"
    }

    /// The pid on a postmaster.pid's first line.
    public static func postmasterPID(in content: String) -> Int32? {
        guard let first = content.split(separator: "\n").first,
              let pid = Int32(first.trimmingCharacters(in: .whitespaces)), pid > 0 else { return nil }
        return pid
    }

    /// The live postmaster the pid file names, if any: a process of this user whose executable is
    /// `postgres`. A live process whose path cannot be read counts as one, so a failed lookup never
    /// lets a running cluster lose its lock file.
    public func runningPostmaster(fileManager: FileManager = .default) -> Int32? {
        guard let data = fileManager.contents(atPath: postmasterPIDFile.path),
              let content = String(data: data, encoding: .utf8),
              let pid = Self.postmasterPID(in: content),
              Self.isPostgresProcess(pid) else { return nil }
        return pid
    }

    public static func isPostgresProcess(_ pid: Int32) -> Bool {
        guard kill(pid, 0) == 0 else { return false }
        var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        guard proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 else { return true }
        let path = String(decoding: buffer.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
        return (path as NSString).lastPathComponent == "postgres"
    }
}
