import SwiftUI

struct ConnectionForm: View {
    @Environment(ConnectionLibrary.self) private var library
    @Environment(\.dismiss) private var dismiss
    @State var profile: ConnectionProfile
    @State private var password = ""
    @State private var isPasswordLoaded = false
    @State private var errorMessage: String?
    @State private var uriErrorMessage: String?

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
        .onChange(of: profile.host) { previous, current in
            if ConnectionProfile.isMongoURI(current) {
                profile.host = previous
                fill(fromURI: current)
            }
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
            ProjectPicker(project: $profile.project)
            Picker("Motor", selection: $profile.engine) {
                ForEach(DatabaseEngine.allCases) { Text($0.displayName).tag($0) }
            }
            Toggle("Producción", isOn: $profile.isProduction)
            Toggle("Solo lectura", isOn: $profile.isReadOnly)
        }
    }

    private var serverSection: some View {
        Section("Servidor") {
            if profile.engine == .mongodb {
                LabeledContent("Llenar con una URI mongodb://") {
                    PasteButton(payloadType: String.self) { fill(fromURI: $0.first ?? "") }
                }
            }
            TextField("Host", text: $profile.host)
            if let uriErrorMessage {
                Text(uriErrorMessage).foregroundStyle(.red)
            }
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
            let saved = try await library.password(for: profile.id)
            // Una URI pegada mientras tanto ya trajo la contraseña.
            guard !isPasswordLoaded else { return }
            password = saved
            isPasswordLoaded = true
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func fill(fromURI uri: String) {
        do {
            let config = try mongoUriConfig(uri: uri)
            profile.useServer(of: config)
            if let uriPassword = config.password {
                password = uriPassword
                isPasswordLoaded = true
            }
            uriErrorMessage = nil
        } catch {
            uriErrorMessage = error.localizedDescription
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
