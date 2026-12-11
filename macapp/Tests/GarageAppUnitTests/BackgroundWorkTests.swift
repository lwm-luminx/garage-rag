import AppKit
import EmbedClient
import GarageXPCKit
import IngestClient
import XCTest
@testable import GarageApp

/// Graceful backgrounding: automatic updates run as background work, the launchers' background
/// launches stay out of the Dock and skip the launch-time update, and older requests keep their QoS.
final class BackgroundWorkTests: XCTestCase {
    func testBackgroundWorkRunsAtUtilityAndLetsTheMacSleep() {
        XCTAssertEqual(GarageWorkPriority.qos(background: true), .utility)
        XCTAssertEqual(GarageWorkPriority.taskPriority(background: true), .utility)
        let options = GarageWorkPriority.activityOptions(background: true)
        XCTAssertTrue(options.contains(.background))
        XCTAssertFalse(options.contains(.userInitiated))
        XCTAssertFalse(options.contains(.idleSystemSleepDisabled))
        XCTAssertTrue(options.contains(.suddenTerminationDisabled))
    }

    func testWorkSomeoneIsWaitingOnStaysUserInitiated() {
        XCTAssertEqual(GarageWorkPriority.qos(background: false), .userInitiated)
        let options = GarageWorkPriority.activityOptions(background: false)
        XCTAssertTrue(options.contains(.userInitiated))
        XCTAssertTrue(options.contains(.idleSystemSleepDisabled))
    }

    func testAutomaticWorkWaitsOutLowPowerModeAndHeat() {
        XCTAssertFalse(GarageWorkPriority.shouldPostponeAutomaticWork(lowPowerMode: false, thermalState: .nominal))
        XCTAssertFalse(GarageWorkPriority.shouldPostponeAutomaticWork(lowPowerMode: false, thermalState: .fair))
        XCTAssertTrue(GarageWorkPriority.shouldPostponeAutomaticWork(lowPowerMode: true, thermalState: .nominal))
        XCTAssertTrue(GarageWorkPriority.shouldPostponeAutomaticWork(lowPowerMode: false, thermalState: .serious))
        XCTAssertTrue(GarageWorkPriority.shouldPostponeAutomaticWork(lowPowerMode: false, thermalState: .critical))
    }

    func testIngestOptionsCarryTheBackgroundFlagAndOldJSONDefaultsToForeground() throws {
        let encoded = try JSONEncoder().encode(IngestOptions(background: true))
        XCTAssertTrue(try JSONDecoder().decode(IngestOptions.self, from: encoded).background)
        let old = try JSONDecoder().decode(IngestOptions.self, from: Data(#"{"include_code": true}"#.utf8))
        XCTAssertFalse(old.background)
    }

    func testBackfillRequestCarriesTheBackgroundFlagAndOldJSONDefaultsToForeground() throws {
        let encoded = try JSONEncoder().encode(EmbedBackfillRequest(model: "m", background: true))
        let decoded = try JSONDecoder().decode(EmbedBackfillRequest.self, from: encoded)
        XCTAssertTrue(decoded.background)
        XCTAssertEqual(decoded.model, "m")
        let old = try JSONDecoder().decode(EmbedBackfillRequest.self, from: Data(#"{"model": "m", "skip_verify": true}"#.utf8))
        XCTAssertFalse(old.background)
        XCTAssertTrue(old.skipVerify)
    }

    func testLauncherOpenedInstancesAreBackgroundLaunches() {
        XCTAssertTrue(AppState.isBackgroundLaunch(["Garage", GarageAppLaunch.backgroundArgument]))
        XCTAssertFalse(AppState.isBackgroundLaunch(["Garage"]))
    }

    func testAutomaticUpdatesToleranceIsAQuarterOfTheIntervalWithinBounds() {
        XCTAssertEqual(AppState.automaticUpdatesTolerance(for: 60 * 60), 15 * 60)
        XCTAssertEqual(AppState.automaticUpdatesTolerance(for: 120), 60)
        XCTAssertEqual(AppState.automaticUpdatesTolerance(for: 24 * 60 * 60), 60 * 60)
    }

    func testTheDockIconFollowsTheMainWindow() {
        XCTAssertEqual(DockPresence.policy(hasVisibleMainWindow: true), .regular)
        XCTAssertEqual(DockPresence.policy(hasVisibleMainWindow: false), .accessory)
    }
}
