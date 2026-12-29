import SwiftUI

/// Versión instalada, siempre a la vista, y el botón para pasar a la siguiente.
struct VersionLabel: View {
    @Environment(Updater.self) private var updater

    var body: some View {
        VStack(spacing: 6) {
            updateControl
            versionButton
        }
        .font(.caption)
        .frame(maxWidth: .infinity)
        .padding(6)
        .background(.bar)
    }

    @ViewBuilder private var updateControl: some View {
        switch updater.state {
        case .idle:
            EmptyView()
        case .available(let version):
            Button("Actualizar a \(version)") {
                Task { await updater.install() }
            }
            .controlSize(.small)
            .help("Descarga la versión nueva y reinicia Comalli")
        case .installing:
            HStack(spacing: 6) {
                ProgressView().controlSize(.mini)
                Text("Actualizando…")
            }
        }
    }

    /// Un clic la copia para reportar un error.
    private var versionButton: some View {
        let version = "Comalli \(Bundle.main.shortVersion)"
        return Button(version) { NSPasteboard.general.replace(with: version) }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .help("Versión instalada: clic para copiarla")
    }
}

extension Bundle {
    var shortVersion: String {
        object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "sin versión"
    }
}
