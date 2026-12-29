import SwiftUI

struct ConnectionForm: View {
    @Environment(ConnectionLibrary.self) private var library
    @Environment(\.dismiss) private var dismiss
    @State var profile: ConnectionProfile
    @State private var password = ""
    @State private var isPasswordLoaded = false
    @State private var errorMessage: String?

    var body: some View {
        VStack(spacing: 0) {
            Form {
                identitySection
                serverSection
                TunnelSection(ssh: $profile.ssh)
                Section {
                    ConnectionTestButton {
                        try await library.test(profile, password: password)
                    }
                    .disabled(!canSubmit)
                    if let errorMessage {
                        Text(errorMessage).foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)
            actions
        }
        .frame(width: 460)
        .task { await loadPassword() }
        .onChange(of: profile.isProduction) { _, isProduction in
            profile.isReadOnly = isProduction
        }
        .onChange(of: profile.engine) { previous, current in
            if profile.port == previous.defaultPort {
                profile.port = current.defaultPort
            }
        }
    }

    private var identitySection: some View {
        Section {
            TextField("Nombre", text: $profile.name)
            TextField("Proyecto", text: $profile.project, prompt: Text("Sin proyecto"))
            Picker("Motor", selection: $profile.engine) {
                ForEach(DatabaseEngine.allCases) { Text($0.displayName).tag($0) }
            }
            Toggle("Producción", isOn: $profile.isProduction)
            Toggle("Solo lectura", isOn: $profile.isReadOnly)
        }
    }

    private var serverSection: some View {
        Section("Servidor") {
            TextField("Host", text: $profile.host)
            TextField("Puerto", value: $profile.port, format: .number.grouping(.never))
            TextField("Usuario", text: $profile.username)
            SecureField("Contraseña", text: $password)
                .disabled(!isPasswordLoaded)
            TextField(profile.engine.databaseFieldLabel, text: $profile.database)
            Toggle("Usar TLS", isOn: $profile.usesTLS)
            if profile.usesTLS {
                FileField(label: "Autoridad propia (PEM)", path: $profile.caPath)
            }
        }
    }

    private var actions: some View {
        HStack {
            Spacer()
            Button("Cancelar", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Guardar") {
                Task { await save() }
            }
            .keyboardShortcut(.defaultAction)
            .disabled(!canSubmit)
        }
        .padding()
    }

    /// Exige haber leído la contraseña: guardar sin ella borraría la existente.
    private var canSubmit: Bool { profile.isValid && isPasswordLoaded }

    private func loadPassword() async {
        do {
            password = try await library.password(for: profile.id)
            isPasswordLoaded = true
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func save() async {
        do {
            try await library.save(profile, password: password)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
