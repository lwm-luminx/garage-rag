import Foundation

/// How hard Garage's long work leans on the Mac. Work someone is waiting on (a button on the
/// Sources page, Update Everything) runs at user-initiated QoS and keeps the Mac awake. Work nobody
/// asked for just now (automatic updates) runs at utility QoS: macOS keeps it off the performance
/// cores when they are busy, throttles it on battery and under heat, and lets the Mac sleep through
/// it. Every step is idempotent, so a run that sleeps or is stopped picks up where it was next time.
public enum GarageWorkPriority {
    public static func qos(background: Bool) -> DispatchQoS {
        background ? .utility : .userInitiated
    }

    public static func taskPriority(background: Bool) -> TaskPriority {
        background ? .utility : .userInitiated
    }

    public static func activityOptions(background: Bool) -> ProcessInfo.ActivityOptions {
        if background {
            // `.background` rather than `.userInitiated`: no App Nap opt-out and no wake lock,
            // just a promise not to be terminated mid-document.
            return [.background, .suddenTerminationDisabled, .automaticTerminationDisabled]
        }
        return [.userInitiated, .idleSystemSleepDisabled, .suddenTerminationDisabled, .automaticTerminationDisabled]
    }

    /// Whether automatic updates should wait for a better moment: Low Power Mode is on, or the
    /// Mac is already hot. NSBackgroundActivityScheduler covers battery and a busy user; these two
    /// it does not always weigh.
    public static func shouldPostponeAutomaticWork(
        lowPowerMode: Bool = ProcessInfo.processInfo.isLowPowerModeEnabled,
        thermalState: ProcessInfo.ThermalState = ProcessInfo.processInfo.thermalState
    ) -> Bool {
        lowPowerMode || thermalState == .serious || thermalState == .critical
    }
}
