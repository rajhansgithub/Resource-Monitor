import Foundation

public enum AppInfo {
    /// One version line for both apps: the bundle carries Cargo.toml's version
    /// (scripts/bundle.sh), so a GitHub release tag means the same on Windows and Mac.
    public static let version: String =
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.0.0-dev"
    public static let name = "Resource Monitor"
    public static let publisher = "Emulsion Labs"
    public static let website = URL(string: "https://emulsionlabs.in/")!
    public static let repo = "rajhansgithub/resource-monitor"
    /// The release asset the Mac updater downloads.
    public static let updateAsset = "ResourceMonitor-mac.zip"
}
