import Foundation

/// Every device-page reader in one place. Not thread-safe: use from one serial queue (the app's device
/// queue); `@unchecked Sendable` only so that queue can capture it.
public final class DeviceReaders: @unchecked Sendable {
    public let drives = DriveReader()
    public let displays = DisplayReader()
    public let power = PowerReader()
    public let bluetooth = BluetoothReader()
    public let network = NetworkPortReader()
    public let chip = ChipReader()

    public init() {}

    /// Runs `body` and returns its result with the wall time it took, in microseconds.
    public static func timed<T>(_ body: () -> T) -> (value: T, micros: Double) {
        let t0 = monotonicNs()
        let v = body()
        return (v, microsSince(t0))
    }
}
