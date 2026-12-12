import Foundation
import GarageDatabase
import XCTest

/// The cluster's layout and command line, which Garage.app and Garage Server share.
final class GarageDatabaseTests: XCTestCase {
    func testNestedBundlesFindGarageApp() {
        let app = URL(fileURLWithPath: "/Applications/Garage.app")
        for nested in [
            "Contents/Library/LoginItems/Garage Server.app",
            "Contents/Helpers/garage-mcp.app",
            "Contents/XPCServices/GarageXPCService.xpc",
        ] {
            XCTAssertEqual(GarageBundleLocation.outermostApp(containing: app.appendingPathComponent(nested)), app, nested)
        }
        XCTAssertEqual(GarageBundleLocation.outermostApp(containing: app), app)
        let tool = URL(fileURLWithPath: "/usr/local/bin")
        XCTAssertEqual(GarageBundleLocation.outermostApp(containing: tool), tool)
    }

    func testLayoutPaths() {
        let layout = GarageClusterLayout(
            dataDirectory: URL(fileURLWithPath: "/data"),
            resources: URL(fileURLWithPath: "/Applications/Garage.app/Contents/Resources")
        )
        XCTAssertEqual(layout.pgData.path, "/data/pgdata")
        XCTAssertEqual(layout.postmasterPIDFile.path, "/data/pgdata/postmaster.pid")
        XCTAssertEqual(layout.tool("pg_ctl").path, "/Applications/Garage.app/Contents/Resources/postgres/bin/pg_ctl")
        XCTAssertEqual(layout.postgresLib.path, "/Applications/Garage.app/Contents/Resources/postgres/lib")
    }

    /// The command line PostgresService started the server with before it moved here, argument for argument.
    func testServerArgumentsOverTheSocket() {
        let arguments = GarageClusterLayout.serverArguments(
            pgData: URL(fileURLWithPath: "/data/pgdata"),
            port: 14824,
            socketDirectory: "/group/s",
            preload: ["vector", "age"],
            configFile: URL(fileURLWithPath: "/R/postgresql.conf")
        )
        XCTAssertEqual(arguments, [
            "-D", "/data/pgdata",
            "-p", "14824",
            "-c", "logging_collector=off",
            "-c", "log_line_prefix=%m [%p] ",
            "-c", "shared_memory_type=mmap",
            "-c", "dynamic_shared_memory_type=mmap",
            "-c", "listen_addresses=",
            "-c", "unix_socket_directories=\"/group/s\"",
            "-c", "unix_socket_permissions=0700",
            "-c", "shared_preload_libraries=vector,age",
            "-c", "search_path=\"$user\", public, ag_catalog",
            "--config-file=/R/postgresql.conf",
        ])
    }

    func testServerArgumentsOnLoopbackWithoutPreloadsOrConfig() {
        let arguments = GarageClusterLayout.serverArguments(
            pgData: URL(fileURLWithPath: "/d"), port: 1, socketDirectory: nil, preload: [], configFile: nil
        )
        XCTAssertTrue(arguments.contains("listen_addresses=localhost"))
        XCTAssertTrue(arguments.contains("unix_socket_directories="))
        XCTAssertFalse(arguments.contains { $0.hasPrefix("shared_preload_libraries") || $0.hasPrefix("search_path") })
        XCTAssertFalse(arguments.contains { $0.hasPrefix("--config-file") })
    }

    func testQuotedSettingDoublesQuotes() {
        XCTAssertEqual(GarageClusterLayout.quotedSetting("/a,b/\"c\""), "\"/a,b/\"\"c\"\"\"")
    }

    func testRuntimeEnvironment() {
        let environment = GarageClusterLayout.runtimeEnvironment(
            base: ["HOME": "/h"], libraryDirectory: URL(fileURLWithPath: "/lib"), password: "p"
        )
        XCTAssertEqual(environment, ["HOME": "/h", "DYLD_LIBRARY_PATH": "/lib", "LC_ALL": "C", "PGPASSWORD": "p"])
    }

    func testPostmasterPIDFile() {
        let ready = "123\n/data\n1\n14824\n/s\n\n0 0\nready   \n"
        XCTAssertTrue(GarageClusterLayout.postmasterPIDFileShowsReady(ready, pid: 123))
        XCTAssertFalse(GarageClusterLayout.postmasterPIDFileShowsReady(ready, pid: 124))
        XCTAssertFalse(GarageClusterLayout.postmasterPIDFileShowsReady(ready.replacingOccurrences(of: "ready", with: "starting"), pid: 123))
        XCTAssertEqual(GarageClusterLayout.postmasterPID(in: ready), 123)
        XCTAssertNil(GarageClusterLayout.postmasterPID(in: "x\n"))
    }

    func testRestartPolicyGivesUpAfterTheLimitWithinTheWindow() {
        var policy = GarageRestartPolicy(limit: 2, window: 60)
        let start = Date(timeIntervalSince1970: 0)
        XCTAssertTrue(policy.allowsRestart(at: start))
        XCTAssertTrue(policy.allowsRestart(at: start.addingTimeInterval(10)))
        XCTAssertFalse(policy.allowsRestart(at: start.addingTimeInterval(20)))
        // Once the first falls out of the window, one more is allowed.
        XCTAssertTrue(policy.allowsRestart(at: start.addingTimeInterval(61)))
    }

    func testNoClusterIsAFailureNotAnInitdb() throws {
        let empty = FileManager.default.temporaryDirectory.appendingPathComponent("garage-db-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: empty) }
        let cluster = PostgresCluster(
            layout: GarageClusterLayout(dataDirectory: empty, resources: empty),
            port: 1,
            socketDirectory: empty.path,
            hasPassword: { true }
        )
        XCTAssertThrowsError(try cluster.start()) { error in
            XCTAssertEqual(error as? PostgresCluster.Failure, .noCluster(empty.appendingPathComponent("pgdata").path))
        }
        XCTAssertFalse(FileManager.default.fileExists(atPath: empty.appendingPathComponent("pgdata").path))
    }
}
