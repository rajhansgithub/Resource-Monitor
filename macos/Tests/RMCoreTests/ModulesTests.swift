import XCTest
@testable import RMCore

// Settings › Modules (the cartridge rack) and the add-on panels' pure logic: registry, stored switches,
// cartridge states and prompts, the rack grid, USB speed verdicts, the mic / camera log, AirPods and Beats
// advertisements, and Software Update parsing.

private func defaults(_ name: String) -> UserDefaults {
    let suite = "ModulesTests.\(name)"
    let d = UserDefaults(suiteName: suite)!
    d.removePersistentDomain(forName: suite)
    return d
}

final class ModulesRegistryTests: XCTestCase {
    func testEveryIDHasOneRow() {
        let ids = Modules.all.map(\.id)
        XCTAssertEqual(ids.count, ModuleID.allCases.count)
        XCTAssertEqual(Set(ids), Set(ModuleID.allCases))
    }

    func testBuiltInsComeFirstThenAddOns() {
        let kinds = Modules.all.map(\.kind)
        let firstAddOn = kinds.firstIndex(of: .addOn) ?? kinds.count
        XCTAssertFalse(kinds[firstAddOn...].contains(.builtIn))
        XCTAssertEqual(Modules.addOns, [.usb, .micCamera, .earbuds, .updates, .thermal])
    }

    func testKeysKeepInsightsAndAchievements() {
        XCTAssertEqual(Modules.info(.insights).key, "insights")
        XCTAssertEqual(Modules.info(.achievements).key, "achievements")
        XCTAssertEqual(Modules.info(.godsEye).key, "mod_godseye")
        XCTAssertEqual(Modules.info(.micCamera).key, "mod_mic_camera")
        XCTAssertEqual(Modules.info(.usb).fittedKey, "mod_usb_fitted")
    }

    func testNeeds() {
        XCTAssertEqual(Modules.info(.admin).needs, .password)
        XCTAssertEqual(Modules.info(.earbuds).needs, .bluetooth)
        XCTAssertEqual(Modules.info(.usb).needs, .nothing)
        XCTAssertEqual(Modules.info(.micCamera).needs, .nothing)
    }

    func testEveryRowIsFilledIn() {
        for m in Modules.all {
            XCTAssertFalse(m.name.isEmpty, m.id.rawValue)
            XCTAssertFalse(m.blurb.isEmpty, m.id.rawValue)
            XCTAssertFalse(m.reads.isEmpty, m.id.rawValue)
            XCTAssertFalse(m.cost.isEmpty, m.id.rawValue)
            XCTAssertFalse(m.runs.isEmpty, m.id.rawValue)
            XCTAssertFalse(m.shows.isEmpty, m.id.rawValue)
        }
    }

    func testFacts() {
        let f = Modules.facts(.earbuds)
        XCTAssertEqual(f.map { $0.key }, ["Type", "Needs", "Runs", "Shows on"])
        XCTAssertEqual(f[0].value, "Add-on")
        XCTAssertEqual(f[1].value, "Bluetooth access")
        XCTAssertEqual(Modules.facts(.bluetooth)[0].value, "Built in")
    }
}

final class ModuleSwitchTests: XCTestCase {
    func testDefaults() {
        let s = Settings()
        for id in [ModuleID.bluetooth, .insights, .achievements, .godsEye, .admin] {
            XCTAssertTrue(s.moduleFitted(id), id.rawValue)
            XCTAssertTrue(s.moduleOn(id), id.rawValue)
        }
        for id in Modules.addOns {
            XCTAssertFalse(s.moduleFitted(id), id.rawValue)
            XCTAssertFalse(s.moduleOn(id), id.rawValue)
        }
        XCTAssertEqual(s.addOnsOn, [])
    }

    func testSlotInSwitchAndPullOut() {
        var s = Settings()
        s.fitModule(.usb)
        XCTAssertTrue(s.moduleFitted(.usb))
        XCTAssertTrue(s.moduleOn(.usb))
        s.setModule(.usb, on: false)
        XCTAssertTrue(s.moduleFitted(.usb))
        XCTAssertFalse(s.moduleOn(.usb))
        s.pullModule(.usb)
        XCTAssertFalse(s.moduleFitted(.usb))
        // Slotting it in again switches it on.
        s.fitModule(.usb)
        XCTAssertTrue(s.moduleOn(.usb))
    }

    func testBuiltInsCannotBePulledOut() {
        var s = Settings()
        s.pullModule(.bluetooth)
        XCTAssertTrue(s.moduleFitted(.bluetooth))
        s.fitModule(.admin)
        XCTAssertEqual(s.modules.fitted, [])
    }

    func testInsightsAndAchievementsUseTheirOwnFields() {
        var s = Settings()
        s.setModule(.insights, on: false)
        s.setModule(.achievements, on: false)
        XCTAssertFalse(s.insights)
        XCTAssertFalse(s.achievements)
        XCTAssertNil(s.modules.on[.insights])
        XCTAssertFalse(s.moduleOn(.insights))
    }

    func testAddOnsOnInShelfOrder() {
        var s = Settings()
        s.fitModule(.thermal)
        s.fitModule(.usb)
        s.fitModule(.earbuds)
        s.setModule(.earbuds, on: false)
        XCTAssertEqual(s.addOnsOn, [.usb, .thermal])
    }

    func testSaveAndLoad() {
        let d = defaults("saveload")
        var m = ModuleSwitches()
        m.on[.godsEye] = false
        m.on[.usb] = true
        m.fitted = [.usb, .updates]
        m.save(d)
        XCTAssertEqual(d.object(forKey: "mod_godseye") as? Bool, false)
        XCTAssertEqual(d.object(forKey: "mod_usb_fitted") as? Bool, true)
        XCTAssertEqual(d.object(forKey: "mod_earbuds_fitted") as? Bool, false)
        XCTAssertNil(d.object(forKey: "mod_bluetooth"))
        // Insights and Achievements are never written under mod_ keys.
        XCTAssertNil(d.object(forKey: "mod_insights"))
        let back = ModuleSwitches.load(d)
        XCTAssertEqual(back, m)
    }

    func testThroughSettingsStore() {
        let d = defaults("store")
        let store = SettingsStore(defaults: d)
        var s = store.load()
        s.fitModule(.micCamera)
        s.setModule(.bluetooth, on: false)
        s.setModule(.achievements, on: false)
        store.save(s)
        XCTAssertEqual(d.object(forKey: "achievements") as? Bool, false)
        let back = store.load()
        XCTAssertTrue(back.moduleOn(.micCamera))
        XCTAssertFalse(back.moduleOn(.bluetooth))
        XCTAssertFalse(back.moduleOn(.achievements))
        XCTAssertEqual(back.modules, s.modules)
    }

    func testRemovingAnOnValueClearsTheKey() {
        let d = defaults("clear")
        var m = ModuleSwitches()
        m.on[.admin] = false
        m.save(d)
        m.on[.admin] = nil
        m.save(d)
        XCTAssertNil(d.object(forKey: "mod_admin"))
    }
}

final class ModuleStateTests: XCTestCase {
    private func inputs(_ s: Settings, bluetooth: BluetoothAccess = .allowed, admin: AdminRun = .idle,
                        later: Set<ModuleID> = []) -> ModuleInputs {
        ModuleInputs(settings: s, bluetooth: bluetooth, admin: admin, later: later)
    }

    func testShelfOffOn() {
        var s = Settings()
        XCTAssertEqual(Modules.state(.usb, inputs(s)), .shelf)
        XCTAssertEqual(Modules.state(.bluetooth, inputs(s)), .on)
        s.setModule(.bluetooth, on: false)
        XCTAssertEqual(Modules.state(.bluetooth, inputs(s)), .off)
        s.fitModule(.usb)
        XCTAssertEqual(Modules.state(.usb, inputs(s)), .on)
    }

    func testEarbudsAccess() {
        var s = Settings()
        s.fitModule(.earbuds)
        XCTAssertEqual(Modules.state(.earbuds, inputs(s, bluetooth: .notDetermined)), .needsAccess(asking: true))
        XCTAssertEqual(Modules.state(.earbuds, inputs(s, bluetooth: .notDetermined, later: [.earbuds])), .needsAccess(asking: false))
        XCTAssertEqual(Modules.state(.earbuds, inputs(s, bluetooth: .denied)), .denied)
        XCTAssertEqual(Modules.state(.earbuds, inputs(s, bluetooth: .allowed)), .on)
        s.setModule(.earbuds, on: false)
        XCTAssertEqual(Modules.state(.earbuds, inputs(s, bluetooth: .notDetermined)), .off)
    }

    func testAdminRun() {
        let s = Settings()
        let until = Date(timeIntervalSince1970: 1_000)
        XCTAssertEqual(Modules.state(.admin, inputs(s)), .ready)
        XCTAssertEqual(Modules.state(.admin, inputs(s, admin: .asking)), .asking)
        XCTAssertEqual(Modules.state(.admin, inputs(s, admin: .live(until: until))), .live(until: until))
        XCTAssertEqual(Modules.state(.admin, inputs(s, admin: .failed("no"))), .failed("no"))
    }

    func testLEDs() {
        XCTAssertEqual(ModuleState.on.led, .lit)
        XCTAssertEqual(ModuleState.live(until: Date()).led, .lit)
        XCTAssertEqual(ModuleState.needsAccess(asking: true).led, .blink)
        XCTAssertEqual(ModuleState.asking.led, .blink)
        XCTAssertEqual(ModuleState.needsAccess(asking: false).led, .amber)
        XCTAssertEqual(ModuleState.ready.led, .amber)
        XCTAssertEqual(ModuleState.denied.led, .amber)
        XCTAssertEqual(ModuleState.failed("x").led, .crit)
        XCTAssertEqual(ModuleState.off.led, .dark)
        XCTAssertEqual(ModuleState.shelf.led, .dark)
        XCTAssertTrue(ModuleState.asking.busy)
        XCTAssertFalse(ModuleState.ready.busy)
    }

    func testSeatedAndLines() {
        XCTAssertTrue(ModuleState.on.seated)
        XCTAssertTrue(ModuleState.ready.seated)
        XCTAssertFalse(ModuleState.off.seated)
        XCTAssertFalse(ModuleState.shelf.inRack)
        XCTAssertTrue(ModuleState.off.inRack)
        XCTAssertEqual(ModuleState.off.line, "Off")
        XCTAssertEqual(ModuleState.needsAccess(asking: true).line, "Needs Bluetooth access")
        XCTAssertEqual(ModuleState.ready.line, "On, asks for password")
    }

    func testReadings() {
        XCTAssertEqual(Modules.reading(.usb, .on).sub, "Shows on Devices › Add-ons.")
        XCTAssertEqual(Modules.reading(.admin, .ready).big, "Ready")
        XCTAssertEqual(Modules.reading(.usb, .shelf).big, "On the shelf")
    }

    func testPrompts() {
        XCTAssertNil(Modules.prompt(.usb, .on))
        XCTAssertNil(Modules.prompt(.usb, .off))
        let ask = Modules.prompt(.earbuds, .needsAccess(asking: true))
        XCTAssertEqual(ask?.buttons.map(\.action), [.allowBluetooth, .later])
        XCTAssertEqual(ask?.tone, .warn)
        let calm = Modules.prompt(.earbuds, .needsAccess(asking: false))
        XCTAssertEqual(calm?.buttons.map(\.action), [.allowBluetooth])
        XCTAssertEqual(calm?.tone, .info)
        XCTAssertEqual(Modules.prompt(.earbuds, .denied)?.buttons.first?.action, .openPrivacy)
        XCTAssertEqual(Modules.prompt(.admin, .ready)?.buttons.first?.action, .runAdmin)
        XCTAssertEqual(Modules.prompt(.admin, .asking)?.buttons.count, 0)
        let failed = Modules.prompt(.admin, .failed("Cancelled"))
        XCTAssertEqual(failed?.tone, .bad)
        XCTAssertEqual(failed?.text, "Cancelled")
        XCTAssertEqual(Modules.prompt(.admin, .failed(""))?.text, "The run did not start.")
    }

    func testDemoRack() {
        let s = ModuleDemo.rack(Settings())
        let i = ModuleInputs(settings: s, bluetooth: ModuleDemo.bluetooth)
        XCTAssertEqual(Modules.state(.godsEye, i), .off)
        XCTAssertEqual(Modules.state(.updates, i), .shelf)
        XCTAssertEqual(Modules.state(.earbuds, i), .needsAccess(asking: true))
        XCTAssertEqual(Modules.state(.admin, i), .ready)
        XCTAssertEqual(Modules.state(.usb, i), .on)
        let all = ModuleDemo.addOns(Settings())
        XCTAssertEqual(all.addOnsOn, Modules.addOns)
    }
}

final class ModuleRackTests: XCTestCase {
    func testColumns() {
        let a = ModuleRack.columns(width: 800, min: 136, gap: 10)
        XCTAssertEqual(a.count, 5)
        XCTAssertEqual(a.width, (800 - 40) / 5, accuracy: 0.001)
        let b = ModuleRack.columns(width: 100, min: 136, gap: 10)
        XCTAssertEqual(b.count, 1)
        XCTAssertEqual(b.width, 100, accuracy: 0.001)
        let c = ModuleRack.columns(width: 1540, min: 136, gap: 10)
        XCTAssertEqual(c.count, 10)
    }

    func testCells() {
        let r = ModuleRack.cells(count: 7, width: 800, min: 136, gap: 10, height: 200)
        XCTAssertEqual(r.cells.count, 7)
        XCTAssertEqual(r.height, 410, accuracy: 0.001)
        // Second row starts at the left.
        XCTAssertEqual(r.cells[5].x, 0, accuracy: 0.001)
        XCTAssertEqual(r.cells[5].y, 210, accuracy: 0.001)
        // The last column ends flush right.
        let last = r.cells[4]
        XCTAssertEqual(last.x + last.w, 800, accuracy: 0.001)
    }

    func testNoCells() {
        let r = ModuleRack.cells(count: 0, width: 800, min: 136, gap: 10, height: 200)
        XCTAssertTrue(r.cells.isEmpty)
        XCTAssertEqual(r.height, 0)
    }
}

final class ModuleUSBTests: XCTestCase {
    func testLinkSpeedSources() {
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: 10_000_000_000, deviceSpeed: 1, hostSpeed: 1), 10_000_000_000)
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: nil, deviceSpeed: 2, hostSpeed: nil), 480_000_000)
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: 0, deviceSpeed: 3, hostSpeed: nil), 5_000_000_000)
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: nil, deviceSpeed: nil, hostSpeed: 2), 1_500_000)
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: nil, deviceSpeed: nil, hostSpeed: 3), 480_000_000)
        XCTAssertEqual(ModuleUSB.linkBps(linkSpeed: nil, deviceSpeed: nil, hostSpeed: 5), 10_000_000_000)
        XCTAssertNil(ModuleUSB.linkBps(linkSpeed: nil, deviceSpeed: 9, hostSpeed: nil))
    }

    func testSupported() {
        XCTAssertEqual(ModuleUSB.supportedBps(bcdUSB: 0x0320), 5_000_000_000)
        XCTAssertEqual(ModuleUSB.supportedBps(bcdUSB: 0x0210), 480_000_000)
        XCTAssertEqual(ModuleUSB.supportedBps(bcdUSB: 0x0110), 12_000_000)
        XCTAssertNil(ModuleUSB.supportedBps(bcdUSB: nil))
    }

    func testVerdicts() {
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0320, linkBps: 480_000_000, kind: .storage), .slow)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0300, linkBps: 480_000_000, kind: .camera), .slow)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0320, linkBps: 5_000_000_000, kind: .storage), .full)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0210, linkBps: 480_000_000, kind: .storage), .slow)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0210, linkBps: 480_000_000, kind: .input), .full)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0200, linkBps: 12_000_000, kind: .input), .full)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0320, linkBps: 480_000_000, kind: .hub), .full)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: nil, linkBps: 480_000_000, kind: .storage), .unknown)
        XCTAssertEqual(ModuleUSB.verdict(bcdUSB: 0x0320, linkBps: nil, kind: .storage), .unknown)
    }

    func testMayBeFaster() {
        XCTAssertTrue(ModuleUSB.mayBeFaster(bcdUSB: 0x0320, linkBps: 5_000_000_000))
        XCTAssertFalse(ModuleUSB.mayBeFaster(bcdUSB: 0x0300, linkBps: 5_000_000_000))
        XCTAssertFalse(ModuleUSB.mayBeFaster(bcdUSB: 0x0320, linkBps: 10_000_000_000))
    }

    func testCanNeverBelowLink() {
        let d = ModuleUSBDevice(id: "a", name: "A", kind: .storage, bcdUSB: 0x0310, linkBps: 10_000_000_000)
        XCTAssertEqual(d.canBps, 10_000_000_000)
        let e = ModuleUSBDevice(id: "b", name: "B", kind: .storage, bcdUSB: 0x0320, linkBps: 480_000_000)
        XCTAssertEqual(e.canBps, 5_000_000_000)
        XCTAssertEqual(e.verdict, .slow)
    }

    func testKinds() {
        XCTAssertEqual(ModuleUSB.kind(classes: [9], name: "Hub"), .hub)
        XCTAssertEqual(ModuleUSB.kind(classes: [8], name: "T7"), .storage)
        XCTAssertEqual(ModuleUSB.kind(classes: [14, 1], name: "BRIO"), .camera)
        XCTAssertEqual(ModuleUSB.kind(classes: [1, 3], name: "Headset"), .audio)
        XCTAssertEqual(ModuleUSB.kind(classes: [3], name: "Keyboard"), .input)
        XCTAssertEqual(ModuleUSB.kind(classes: [255], name: "iPhone"), .phone)
        XCTAssertEqual(ModuleUSB.kind(classes: [], name: "Mystery"), .other)
    }

    func testFraction() {
        XCTAssertEqual(ModuleUSB.fraction(nil), 0)
        XCTAssertEqual(ModuleUSB.fraction(20_000_000_000), 1, accuracy: 0.0001)
        XCTAssertEqual(ModuleUSB.fraction(1_500_000), 0.04, accuracy: 0.0001)
        XCTAssertLessThan(ModuleUSB.fraction(480_000_000), ModuleUSB.fraction(5_000_000_000))
    }

    func testSortedSlowFirst() {
        let list = ModuleUSB.sorted(ModuleDemo.usb)
        XCTAssertEqual(list.first?.id, "usb-ssd")
        XCTAssertEqual(list.filter { $0.verdict == .slow }.count, 1)
    }
}

final class ModuleAVTests: XCTestCase {
    private let t0 = Date(timeIntervalSince1970: 1_000_000)

    private func mic(_ running: Bool, _ apps: [String] = []) -> AVDevice {
        AVDevice(id: "m", name: "Mic", kind: .microphone, running: running, apps: apps)
    }

    func testFirstFeedIsApproximate() {
        var log = AVLog()
        log.feed([mic(true, ["Zoom"])], now: t0)
        XCTAssertEqual(log.uses.count, 1)
        XCTAssertTrue(log.uses[0].approximate)
        XCTAssertEqual(log.open(.microphone).count, 1)
    }

    func testOpenAndClose() {
        var log = AVLog()
        log.feed([mic(false)], now: t0)
        log.feed([mic(true, ["Zoom"])], now: t0.addingTimeInterval(10))
        XCTAssertFalse(log.uses[0].approximate)
        log.feed([mic(true, ["Zoom", "Teams"])], now: t0.addingTimeInterval(20))
        XCTAssertEqual(log.uses[0].apps, ["Zoom", "Teams"])
        log.feed([mic(false)], now: t0.addingTimeInterval(70))
        XCTAssertEqual(log.open(.microphone).count, 0)
        let last = log.last(.microphone)
        XCTAssertEqual(last?.stop, t0.addingTimeInterval(70))
        XCTAssertEqual(last?.start, t0.addingTimeInterval(10))
    }

    func testDeviceGoneClosesUse() {
        var log = AVLog()
        log.feed([], now: t0)
        log.feed([mic(true)], now: t0.addingTimeInterval(1))
        log.feed([], now: t0.addingTimeInterval(5))
        XCTAssertEqual(log.uses.count, 1)
        XCTAssertNotNil(log.uses[0].stop)
    }

    func testKeepsTheNewest() {
        var log = AVLog()
        log.feed([], now: t0)
        for i in 0..<40 {
            log.feed([mic(true)], now: t0.addingTimeInterval(Double(i * 10)))
            log.feed([mic(false)], now: t0.addingTimeInterval(Double(i * 10 + 5)))
        }
        XCTAssertEqual(log.uses.count, AVLog.keep)
        XCTAssertEqual(log.recent(1).first?.start, t0.addingTimeInterval(390))
    }

    func testRecentPutsOpenFirst() {
        let demo = ModuleDemo.av(now: t0)
        let r = demo.log.recent(6)
        XCTAssertTrue(r[0].now)
        XCTAssertTrue(r[1].now)
        XCTAssertFalse(r[2].now)
    }

    func testWords() {
        XCTAssertEqual(AVLog.names([]), "")
        XCTAssertEqual(AVLog.names(["Zoom", "Zoom"]), "Zoom")
        XCTAssertEqual(AVLog.names(["Zoom", "Teams"]), "Zoom and Teams")
        XCTAssertEqual(AVLog.names(["Zoom", "Teams", "Meet"]), "Zoom and 2 more")
        XCTAssertEqual(AVLog.span(45), "45 s")
        XCTAssertEqual(AVLog.span(720), "12 min")
        XCTAssertEqual(AVLog.span(3 * 3600), "3 h")
        XCTAssertEqual(AVLog.span(3 * 86400), "3 d")
        XCTAssertEqual(AVLog.clock(754), "12:34")
        XCTAssertEqual(AVLog.clock(3900), "1 h 05")
    }
}

final class ModuleEarbudsTests: XCTestCase {
    /// 4C 00 | 07 19 | 01 | model | status | buds | charge+case | ...
    private func advert(model: UInt16, status: UInt8, buds: UInt8, chargeCase: UInt8) -> [UInt8] {
        [0x4C, 0x00, 0x07, 0x19, 0x01, UInt8(model >> 8), UInt8(model & 0xFF), status, buds, chargeCase, 0x00, 0x00]
    }

    func testAirPodsPro() {
        // Status bit 5 clear: left is the high nibble. Left 80, right 70, case 40; case charging.
        let a = ProximityPairing.parse(advert(model: 0x0E20, status: 0x01, buds: 0x87, chargeCase: 0x44))
        XCTAssertEqual(a?.name, "AirPods Pro")
        XCTAssertEqual(a?.left, 80)
        XCTAssertEqual(a?.right, 70)
        XCTAssertEqual(a?.caseLevel, 40)
        XCTAssertEqual(a?.chargingCase, true)
        XCTAssertEqual(a?.chargingLeft, false)
    }

    func testFlipped() {
        // Status bit 5 set: the nibbles swap, and so do the charging bits (0x02 left unflipped, 0x01 flipped).
        let a = ProximityPairing.parse(advert(model: 0x1420, status: 0x21, buds: 0x87, chargeCase: 0x1F))
        XCTAssertEqual(a?.left, 70)
        XCTAssertEqual(a?.right, 80)
        XCTAssertNil(a?.caseLevel)
        XCTAssertEqual(a?.chargingLeft, true)
        XCTAssertEqual(a?.chargingRight, false)
        let b = ProximityPairing.parse(advert(model: 0x1420, status: 0x01, buds: 0x87, chargeCase: 0x2F))
        XCTAssertEqual(b?.chargingLeft, true)
        XCTAssertEqual(b?.chargingRight, false)
    }

    func testNotReportedAndRejected() {
        XCTAssertNil(ProximityPairing.parse(advert(model: 0x0E20, status: 0, buds: 0xFF, chargeCase: 0x0F)))
        XCTAssertNil(ProximityPairing.parse([0x4C, 0x00, 0x10, 0x05, 0x01]))
        var other = advert(model: 0x0E20, status: 0, buds: 0x88, chargeCase: 0x05)
        other[0] = 0x06
        XCTAssertNil(ProximityPairing.parse(other))
        XCTAssertNil(ProximityPairing.parse(Array(advert(model: 0x0E20, status: 0, buds: 0x88, chargeCase: 0x05).prefix(9))))
    }

    func testSingleBattery() {
        let a = ProximityPairing.parse(advert(model: 0x0A20, status: 0x01, buds: 0x3F, chargeCase: 0x0F))
        XCTAssertEqual(a?.single, true)
        let r = ProximityPairing.reading(id: "x", a!, rssi: -70)
        XCTAssertEqual(r.single, 30)
        XCTAssertNil(r.left)
        XCTAssertEqual(r.source, .nearby)
        XCTAssertEqual(r.lowest, 30)
    }

    func testUnknownModel() {
        XCTAssertEqual(ProximityPairing.modelName(0x9999), "AirPods or Beats")
    }

    func testConnected() {
        let levels: [(label: String, percent: Int)] = [(label: "Left", percent: 80), (label: "Right", percent: 70), (label: "Case", percent: 40)]
        let r = ProximityPairing.connected(id: "a", name: "Raj's AirPods Pro", batteries: levels)
        XCTAssertEqual(r?.left, 80)
        XCTAssertEqual(r?.caseLevel, 40)
        XCTAssertEqual(r?.source, .connected)
        let one: [(label: String, percent: Int)] = [(label: "", percent: 55)]
        let overEar = ProximityPairing.connected(id: "b", name: "AirPods Max", batteries: one)
        XCTAssertEqual(overEar?.single, 55)
        XCTAssertNil(ProximityPairing.connected(id: "c", name: "Magic Mouse", batteries: one))
    }

    func testMergeFoldsTheSamePair() {
        let mine = PodsReading(id: "c", name: "Raj's AirPods Pro", left: 80, right: 70, source: .connected)
        var near = PodsReading(id: "n", name: "AirPods Pro", left: 80, right: 70, caseLevel: 40, source: .nearby, rssi: -40)
        near.chargingCase = true
        let far = PodsReading(id: "f", name: "Beats Fit Pro", left: 20, right: 30, caseLevel: 50, source: .nearby, rssi: -80)
        let loud = PodsReading(id: "l", name: "AirPods Max", single: 60, source: .nearby, rssi: -50)
        let out = ProximityPairing.merge(connected: [mine], nearby: [far, near, loud])
        XCTAssertEqual(out.map(\.id), ["c", "l", "f"])
        XCTAssertEqual(out[0].caseLevel, 40)
        XCTAssertTrue(out[0].chargingCase)
    }

    func testMergeKeepsADifferentPair() {
        let mine = PodsReading(id: "c", name: "Raj's AirPods Pro", left: 80, right: 70, source: .connected)
        let other = PodsReading(id: "n", name: "AirPods Pro", left: 20, right: 30, caseLevel: 40, source: .nearby, rssi: -60)
        let out = ProximityPairing.merge(connected: [mine], nearby: [other])
        XCTAssertEqual(out.count, 2)
        XCTAssertNil(out[0].caseLevel)
    }
}

final class ModuleUpdatesTests: XCTestCase {
    func testSettingsFile() throws {
        let when = Date(timeIntervalSince1970: 1_765_000_000)
        var macOS: [String: Any] = ["Display Name": "macOS Sequoia 15.2", "Display Version": "15.2"]
        macOS["Identifier"] = "MSU_UPDATE_24C101_patch_15.2"
        macOS["MobileSoftwareUpdate"] = true
        let safari: [String: Any] = ["Display Name": "Safari", "Display Version": "18.2"]
        let recommended: [[String: Any]] = [macOS, safari]
        let root: [String: Any] = [
            "LastRecommendedUpdatesAvailable": 2,
            "RecommendedUpdates": recommended,
            "LastSuccessfulDate": when,
            "AutomaticCheckEnabled": true,
            "AutomaticDownload": false,
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: root, format: .binary, options: 0)
        let u = try XCTUnwrap(SoftwareUpdates.parse(plist: data))
        XCTAssertEqual(u.count, 2)
        XCTAssertEqual(u.waiting, 2)
        XCTAssertEqual(u.items.map(\.title), ["macOS Sequoia 15.2", "Safari"])
        XCTAssertEqual(u.items[0].restart, true)
        XCTAssertNil(u.items[1].restart)
        XCTAssertTrue(u.needsRestart)
        XCTAssertEqual(u.lastCheck, when)
        XCTAssertEqual(u.automaticCheck, true)
        XCTAssertEqual(u.automaticDownload, false)
    }

    func testEmptySettingsFile() {
        let u = SoftwareUpdates.parse([:])
        XCTAssertNil(u.count)
        XCTAssertEqual(u.waiting, 0)
        XCTAssertFalse(u.needsRestart)
        XCTAssertNil(SoftwareUpdates.parse(plist: Data("not a plist".utf8)))
    }

    func testCountWithoutItems() {
        let u = SoftwareUpdates.parse(["LastUpdatesAvailable": 3])
        XCTAssertEqual(u.waiting, 3)
    }

    func testList() {
        let text = """
        Software Update Tool

        Finding available software
        Software Update found the following new or updated software:
        * Label: macOS Sequoia 15.2-24C101
        \tTitle: macOS Sequoia 15.2, Version: 15.2, Size: 3080640KiB, Recommended: YES, Action: restart,
        * Label: Safari18.2SequoiaAuto-18.2
        \tTitle: Safari, Version: 18.2, Size: 186270KiB, Recommended: YES,
        * Label: Command Line Tools for Xcode-16.2
        \tTitle: Command Line Tools for Xcode, Version: 16.2, Size: 1.2G, Recommended: NO,
        """
        let items = SoftwareUpdates.parse(list: text)
        XCTAssertEqual(items.count, 3)
        XCTAssertEqual(items[0].title, "macOS Sequoia 15.2")
        XCTAssertEqual(items[0].version, "15.2")
        XCTAssertEqual(items[0].bytes, 3_080_640 * 1024)
        XCTAssertEqual(items[0].restart, true)
        XCTAssertEqual(items[0].recommended, true)
        XCTAssertEqual(items[1].restart, false)
        XCTAssertFalse(items[1].needsRestart)
        XCTAssertEqual(items[2].recommended, false)
        XCTAssertEqual(items[2].bytes, UInt64(1.2 * 1_073_741_824))
    }

    func testListNothingNew() {
        XCTAssertEqual(SoftwareUpdates.parse(list: "Software Update Tool\n\nFinding available software\nNo new software available.\n").count, 0)
    }

    func testSizes() {
        XCTAssertEqual(SoftwareUpdates.size("1024K"), 1_048_576)
        XCTAssertEqual(SoftwareUpdates.size("2M"), 2_097_152)
        XCTAssertEqual(SoftwareUpdates.size("512"), 512)
        XCTAssertNil(SoftwareUpdates.size("big"))
    }

    func testTitleWithComma() {
        let items = SoftwareUpdates.parse(list: "\tTitle: Pro Video Formats, 2.3, Version: 2.3.1, Size: 100KiB, Recommended: YES,")
        XCTAssertEqual(items.first?.title, "Pro Video Formats, 2.3")
        XCTAssertEqual(items.first?.version, "2.3.1")
    }

    func testMacOSUpdateNeedsRestartByDefault() {
        XCTAssertTrue(UpdateItem(title: "macOS Tahoe 26.1").needsRestart)
        XCTAssertFalse(UpdateItem(title: "Safari").needsRestart)
    }
}
