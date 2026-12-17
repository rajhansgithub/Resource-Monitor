import XCTest
@testable import RMSensors

final class SamplerTests: XCTestCase {
    func testSampleRuns() {
        let s = SystemSampler()
        _ = s.sample(SampleOptions())
        let b = s.sample(SampleOptions())
        XCTAssertGreaterThan(b.uptime, 0)
    }
}
