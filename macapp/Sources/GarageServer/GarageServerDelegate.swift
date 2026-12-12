import AppKit
import GarageDatabase
import OSLog

private let logger = Logger(subsystem: GarageServerIdentity.bundleIdentifier, category: "GarageServer")

/// Starts the cluster at launch, starts it again when it dies on its own (`GarageRestartPolicy`),
/// stops it at quit, and quits on `GarageServerIdentity.quitNotification`. When Garage.app's own
/// server already serves the cluster, it adopts that one and stops nothing at quit.
@MainActor
final class GarageServerDelegate: NSObject, NSApplicationDelegate {
    private let cluster = PostgresCluster()
    private let work = DispatchQueue(label: "me.rickmark.garage-rag.server.cluster", qos: .utility)
    private var restartPolicy = GarageRestartPolicy()
    private var quitObserver: NSObjectProtocol?
    private var isQuitting = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        quitObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name(GarageServerIdentity.quitNotification),
            object: nil,
            queue: .main
        ) { _ in
            MainActor.assumeIsolated { NSApp.terminate(nil) }
        }
        cluster.onUnexpectedExit = { [weak self] status in
            Task { @MainActor in self?.databaseExited(status: status) }
        }
        startCluster()
    }

    private func startCluster() {
        let cluster = self.cluster
        work.async { [weak self] in
            let result = Result { try cluster.start() }
            Task { @MainActor in self?.clusterStarted(result) }
        }
    }

    private func clusterStarted(_ result: Result<PostgresCluster.Outcome, Error>) {
        switch result {
        case .success(.started(let pid)):
            logger.info("The database is up (postgres \(pid, privacy: .public))")
        case .success(.adopted(let pid)):
            logger.info("The database is already up (postgres \(pid, privacy: .public), not ours)")
        case .failure(let error):
            logger.error("The database did not start: \(error.localizedDescription, privacy: .public)")
            NSApp.terminate(nil)
        }
    }

    private func databaseExited(status: Int32) {
        guard !isQuitting else { return }
        guard restartPolicy.allowsRestart() else {
            logger.error("The database keeps stopping (last exit status \(status, privacy: .public)); quitting")
            NSApp.terminate(nil)
            return
        }
        logger.info("The database stopped (exit status \(status, privacy: .public)); starting it again")
        startCluster()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !isQuitting else { return .terminateLater }
        isQuitting = true
        let cluster = self.cluster
        work.async {
            cluster.stop()
            DispatchQueue.main.async { sender.reply(toApplicationShouldTerminate: true) }
        }
        return .terminateLater
    }
}
