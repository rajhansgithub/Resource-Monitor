import XCTest
@testable import RMCore

final class VersionTests: XCTestCase {
    func testVersionPresent() {
        XCTAssertFalse(AppInfo.version.isEmpty)
    }
}
