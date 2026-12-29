import SwiftUI
import UniformTypeIdentifiers

struct TunnelSection: View {
    @Binding var ssh: SSHSettings

    var body: some View {
        Section {
            Toggle("Conectar por un túnel SSH", isOn: $ssh.isEnabled)
            if ssh.isEnabled {
                TextField("Servidor SSH", text: $ssh.host, prompt: Text("Host o alias de ~/.ssh/config"))
                TextField(
                    "Puerto SSH",
                    value: $ssh.port,
                    format: .number.grouping(.never),
                    prompt: Text("El de tu configuración")
                )
                TextField("Usuario SSH", text: $ssh.username, prompt: Text("El de tu configuración"))
                FileField(label: "Clave privada", path: $ssh.keyPath)
            }
        } footer: {
            if ssh.isEnabled {
                Text("""
                    Usa tu agente SSH o una clave sin frase. El servidor ya debe estar en \
                    known_hosts: conéctate una vez con ssh desde Terminal.
                    """)
            }
        }
    }
}

struct FileField: View {
    let label: String
    @Binding var path: String
    @State private var isChoosing = false

    var body: some View {
        LabeledContent(label) {
            HStack {
                Text(path.nilIfEmpty.map { URL(filePath: $0).lastPathComponent } ?? "Ninguna")
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .help(path)
                if !path.isEmpty {
                    Button("Quitar", systemImage: "xmark.circle.fill") { path = "" }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                }
                Button("Elegir…") { isChoosing = true }
            }
        }
        .fileImporter(isPresented: $isChoosing, allowedContentTypes: [.item]) { result in
            if case .success(let url) = result {
                path = url.path
            }
        }
        // Las claves viven en `.ssh`, que el panel oculta por defecto.
        .fileDialogBrowserOptions(.includeHiddenFiles)
    }
}
