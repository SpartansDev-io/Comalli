import Foundation

/// Pasa las contraseñas a la versión nueva durante una actualización.
///
/// Sin una cuenta de Apple Developer, macOS liga cada contraseña a la compilación
/// exacta que la escribió, y la versión siguiente tendría que pedir permiso para
/// leerlas. Escribirlas sí puede, y con eso pasan a ser suyas. Viajan por una tubería
/// entre los dos procesos: nunca tocan el disco ni los argumentos.
enum PasswordHandover {
    static let argument = "--receive-passwords"

    /// Si falla no se pierde nada: macOS pedirá permiso en la versión nueva.
    static func send(_ passwords: [UUID: String], to app: URL) throws {
        guard !passwords.isEmpty, let executable = Bundle(url: app)?.executableURL else { return }
        let data = try JSONEncoder().encode(passwords)
        let input = Pipe()
        let process = Process()
        process.executableURL = executable
        process.arguments = [argument]
        process.standardInput = input
        try process.run()
        try input.fileHandleForWriting.write(contentsOf: data)
        try input.fileHandleForWriting.close()
        process.waitUntilExit()
    }

    static func receive(
        from input: FileHandle = .standardInput,
        into store: any CredentialStore
    ) async {
        guard let data = try? input.readToEnd(),
              let passwords = try? JSONDecoder().decode([UUID: String].self, from: data) else { return }
        for (id, password) in passwords {
            try? await store.setPassword(password, for: id)
        }
    }
}
