import SwiftUI

/// Versión instalada, siempre a la vista. Un clic la copia para reportar un error.
struct VersionLabel: View {
    var body: some View {
        let version = "Comalli \(Bundle.main.shortVersion)"
        Button(version) { NSPasteboard.general.replace(with: version) }
            .buttonStyle(.plain)
            .font(.caption)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity)
            .padding(6)
            .background(.bar)
            .help("Versión instalada: clic para copiarla")
    }
}

extension Bundle {
    var shortVersion: String {
        object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "sin versión"
    }
}
