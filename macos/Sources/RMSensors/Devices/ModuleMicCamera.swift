import CoreAudio
import CoreMediaIO
import Foundation

/// A process running audio input on a microphone (macOS 14.2+ Core Audio process objects).
public struct DeviceAVUser: Sendable, Equatable {
    public var pid: Int32
    public var bundleID: String?
    public init(pid: Int32, bundleID: String?) { self.pid = pid; self.bundleID = bundleID }
}

/// A microphone (Core Audio input device) or camera (Core Media I/O device) and whether some app runs it.
public struct DeviceAVInput: Sendable, Equatable {
    public enum Kind: Sendable, Equatable { case microphone, camera }
    /// "mic-<uid>" / "cam-<uid>".
    public var id: String
    public var name: String
    public var kind: Kind
    public var running: Bool
    /// Who runs input on it (microphones on macOS 14.2+; empty otherwise).
    public var users: [DeviceAVUser]

    public init(id: String, name: String, kind: Kind, running: Bool, users: [DeviceAVUser] = []) {
        self.id = id; self.name = name; self.kind = kind; self.running = running; self.users = users
    }
}

/// Microphones and cameras in use, with no permission prompt: nothing is opened or recorded. Reads
/// `kAudioDevicePropertyDeviceIsRunningSomewhere` on every Core Audio device with input streams and
/// `kCMIODevicePropertyDeviceIsRunningSomewhere` on every camera. On macOS 14.2 and later the Core Audio
/// process objects also say which process runs input, and on which device.
///
/// `startWatching` makes it event-driven: macOS calls back when a device starts or stops, or devices come
/// and go. Use from one serial queue (the one passed to `startWatching`).
public final class DeviceMicCameraReader: @unchecked Sendable {
    private var audioListeners: [(AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyListenerBlock)] = []
    private var cameraListeners: [(CMIOObjectID, CMIOObjectPropertyAddress, CMIOObjectPropertyListenerBlock)] = []
    private var watchQueue: DispatchQueue?
    private var onChange: (@Sendable () -> Void)?
    public private(set) var notes: [String] = []

    public init() {}

    public func read() -> [DeviceAVInput] {
        microphones() + cameras()
    }

    // MARK: microphones

    public func microphones() -> [DeviceAVInput] {
        var users: [AudioObjectID: [DeviceAVUser]] = [:]
        if #available(macOS 14.2, *) { users = DeviceMicCameraReader.inputUsers() }
        return DeviceMicCameraReader.inputDevices().map { id in
            let uid = DeviceMicCameraReader.audioString(id, kAudioDevicePropertyDeviceUID) ?? "\(id)"
            let name = DeviceMicCameraReader.audioString(id, kAudioObjectPropertyName) ?? "Microphone"
            let running = DeviceMicCameraReader.audioUInt32(id, kAudioDevicePropertyDeviceIsRunningSomewhere) ?? 0 != 0
            return DeviceAVInput(id: "mic-\(uid)", name: name, kind: .microphone, running: running, users: users[id] ?? [])
        }
    }

    static func address(_ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain)
    }

    static func audioIDs(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> [AudioObjectID] {
        var addr = address(selector, scope)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(object, &addr, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(object, &addr, 0, nil, &size, &ids) == noErr else { return [] }
        return Array(ids.prefix(Int(size) / MemoryLayout<AudioObjectID>.size))
    }

    /// Every device with input streams.
    static func inputDevices() -> [AudioObjectID] {
        audioIDs(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices).filter { id in
            var addr = address(kAudioDevicePropertyStreams, kAudioObjectPropertyScopeInput)
            var size: UInt32 = 0
            return AudioObjectGetPropertyDataSize(id, &addr, 0, nil, &size) == noErr && size > 0
        }
    }

    static func audioUInt32(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> UInt32? {
        var addr = address(selector)
        var v: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectGetPropertyData(id, &addr, 0, nil, &size, &v) == noErr ? v : nil
    }

    static func audioString(_ id: AudioObjectID, _ selector: AudioObjectPropertySelector) -> String? {
        var addr = address(selector)
        var ref: Unmanaged<CFString>? = nil
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        let st = withUnsafeMutablePointer(to: &ref) { AudioObjectGetPropertyData(id, &addr, 0, nil, &size, $0) }
        guard st == noErr, let s = ref?.takeRetainedValue() else { return nil }
        let t = (s as String).trimmingCharacters(in: .whitespaces)
        return t.isEmpty ? nil : t
    }

    /// Processes running audio input, by the input devices they use (macOS 14.2+).
    @available(macOS 14.2, *)
    static func inputUsers() -> [AudioObjectID: [DeviceAVUser]] {
        var out: [AudioObjectID: [DeviceAVUser]] = [:]
        for p in audioIDs(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyProcessObjectList) {
            guard audioUInt32(p, kAudioProcessPropertyIsRunningInput) ?? 0 != 0 else { continue }
            var pid: pid_t = 0
            var addr = address(kAudioProcessPropertyPID)
            var size = UInt32(MemoryLayout<pid_t>.size)
            guard AudioObjectGetPropertyData(p, &addr, 0, nil, &size, &pid) == noErr else { continue }
            let user = DeviceAVUser(pid: pid, bundleID: audioString(p, kAudioProcessPropertyBundleID))
            for d in audioIDs(p, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeInput) {
                out[d, default: []].append(user)
            }
        }
        return out
    }

    // MARK: cameras

    static func cmio(_ selector: Int) -> CMIOObjectPropertyAddress {
        CMIOObjectPropertyAddress(mSelector: CMIOObjectPropertySelector(selector),
                                  mScope: CMIOObjectPropertyScope(kCMIOObjectPropertyScopeGlobal),
                                  mElement: CMIOObjectPropertyElement(0))
    }

    static func cameraIDs() -> [CMIOObjectID] {
        var addr = cmio(Int(kCMIOHardwarePropertyDevices))
        let system = CMIOObjectID(kCMIOObjectSystemObject)
        var size: UInt32 = 0
        guard CMIOObjectGetPropertyDataSize(system, &addr, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [CMIOObjectID](repeating: 0, count: Int(size) / MemoryLayout<CMIOObjectID>.size)
        var used: UInt32 = 0
        guard CMIOObjectGetPropertyData(system, &addr, 0, nil, size, &used, &ids) == noErr else { return [] }
        return Array(ids.prefix(Int(used) / MemoryLayout<CMIOObjectID>.size))
    }

    static func cameraString(_ id: CMIOObjectID, _ selector: Int) -> String? {
        var addr = cmio(selector)
        var ref: Unmanaged<CFString>? = nil
        let size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        var used: UInt32 = 0
        let st = withUnsafeMutablePointer(to: &ref) { CMIOObjectGetPropertyData(id, &addr, 0, nil, size, &used, $0) }
        guard st == noErr, let s = ref?.takeRetainedValue() else { return nil }
        let t = (s as String).trimmingCharacters(in: .whitespaces)
        return t.isEmpty ? nil : t
    }

    static func cameraRunning(_ id: CMIOObjectID) -> Bool {
        var addr = cmio(Int(kCMIODevicePropertyDeviceIsRunningSomewhere))
        var v: UInt32 = 0
        var used: UInt32 = 0
        let st = CMIOObjectGetPropertyData(id, &addr, 0, nil, UInt32(MemoryLayout<UInt32>.size), &used, &v)
        return st == noErr && v != 0
    }

    public func cameras() -> [DeviceAVInput] {
        DeviceMicCameraReader.cameraIDs().map { id in
            let uid = DeviceMicCameraReader.cameraString(id, Int(kCMIODevicePropertyDeviceUID)) ?? "\(id)"
            let name = DeviceMicCameraReader.cameraString(id, Int(kCMIOObjectPropertyName)) ?? "Camera"
            return DeviceAVInput(id: "cam-\(uid)", name: name, kind: .camera, running: DeviceMicCameraReader.cameraRunning(id))
        }
    }

    // MARK: watching

    /// Call back on `queue` whenever a microphone or camera starts or stops, or devices come and go.
    public func startWatching(queue: DispatchQueue, onChange: @escaping @Sendable () -> Void) {
        stopWatching()
        watchQueue = queue
        self.onChange = onChange
        rewire()
    }

    public func stopWatching() {
        guard let q = watchQueue else { return }
        for (id, a, block) in audioListeners {
            var addr = a
            AudioObjectRemovePropertyListenerBlock(id, &addr, q, block)
        }
        for (id, a, block) in cameraListeners {
            var addr = a
            CMIOObjectRemovePropertyListenerBlock(id, &addr, q, block)
        }
        audioListeners.removeAll()
        cameraListeners.removeAll()
        watchQueue = nil
        onChange = nil
    }

    public var watching: Bool { watchQueue != nil }

    /// Listen to the device lists and to every device's "running somewhere".
    private func rewire() {
        guard let q = watchQueue, let changed = onChange else { return }
        for (id, a, block) in audioListeners {
            var addr = a
            AudioObjectRemovePropertyListenerBlock(id, &addr, q, block)
        }
        for (id, a, block) in cameraListeners {
            var addr = a
            CMIOObjectRemovePropertyListenerBlock(id, &addr, q, block)
        }
        audioListeners.removeAll()
        cameraListeners.removeAll()

        // A list change re-wires after this callback returns (never from inside it).
        let listChanged: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
            q.async { self?.rewire() }
            changed()
        }
        addAudio(AudioObjectID(kAudioObjectSystemObject), DeviceMicCameraReader.address(kAudioHardwarePropertyDevices), q, listChanged)
        let running: AudioObjectPropertyListenerBlock = { _, _ in changed() }
        for id in DeviceMicCameraReader.inputDevices() {
            addAudio(id, DeviceMicCameraReader.address(kAudioDevicePropertyDeviceIsRunningSomewhere), q, running)
        }

        let camerasChanged: CMIOObjectPropertyListenerBlock = { [weak self] _, _ in
            q.async { self?.rewire() }
            changed()
        }
        addCamera(CMIOObjectID(kCMIOObjectSystemObject), DeviceMicCameraReader.cmio(Int(kCMIOHardwarePropertyDevices)), q, camerasChanged)
        let cameraRunning: CMIOObjectPropertyListenerBlock = { _, _ in changed() }
        for id in DeviceMicCameraReader.cameraIDs() {
            addCamera(id, DeviceMicCameraReader.cmio(Int(kCMIODevicePropertyDeviceIsRunningSomewhere)), q, cameraRunning)
        }
        notes = ["mic/camera: \(audioListeners.count) Core Audio and \(cameraListeners.count) Core Media I/O listener(s)"]
    }

    private func addAudio(_ id: AudioObjectID, _ a: AudioObjectPropertyAddress, _ q: DispatchQueue, _ block: @escaping AudioObjectPropertyListenerBlock) {
        var addr = a
        if AudioObjectAddPropertyListenerBlock(id, &addr, q, block) == noErr { audioListeners.append((id, a, block)) }
    }

    private func addCamera(_ id: CMIOObjectID, _ a: CMIOObjectPropertyAddress, _ q: DispatchQueue, _ block: @escaping CMIOObjectPropertyListenerBlock) {
        var addr = a
        if CMIOObjectAddPropertyListenerBlock(id, &addr, q, block) == noErr { cameraListeners.append((id, a, block)) }
    }
}
