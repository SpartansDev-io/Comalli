import Foundation
import Security

/// La copia de Comalli que está corriendo.
struct InstalledApp: Sendable {
    let url: URL
    let version: String

    static let current = InstalledApp(url: Bundle.main.bundleURL, version: Bundle.main.shortVersion)

    /// Lo llevan las versiones publicadas; las compiladas en local tienen firma ad hoc.
    var hasCertificate: Bool {
        guard let code = try? CodeSignature.staticCode(at: url) else { return false }
        return CodeSignature.hasCertificate(code)
    }

    /// En el mismo volumen que la app, para que reemplazarla sea un cambio de nombre.
    func makeStagingFolder() throws -> URL {
        let parent = url.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parent.path) else {
            throw UpdateError.notWritable(parent.path)
        }
        return try FileManager.default.url(
            for: .itemReplacementDirectory,
            in: .userDomainMask,
            appropriateFor: url,
            create: true
        )
    }

    /// Exige la misma firma y una versión mayor: una versión vieja también está
    /// bien firmada, y aceptarla permitiría reabrir errores ya corregidos.
    func checkCanBeReplaced(by candidate: URL) throws {
        try CodeSignature.check(candidate, matchesSignerOf: url)
        guard let bundle = Bundle(url: candidate), bundle.shortVersion.isNewer(than: version) else {
            throw UpdateError.notNewer
        }
    }

    /// Asíncrona para no bloquear el hilo principal.
    func replace(with candidate: URL, passwords: [UUID: String]) async throws {
        _ = try FileManager.default.replaceItemAt(url, withItemAt: candidate)
        try? FileManager.default.removeItem(at: candidate.deletingLastPathComponent())
        try? PasswordHandover.send(passwords, to: url)
    }

    /// Espera a que este proceso termine: abrirla antes solo traería al frente esta copia.
    func reopenAfterExit() throws {
        let process = Process()
        process.executableURL = URL(filePath: "/bin/sh")
        process.arguments = [
            "-c", #"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; open "$1""#,
            String(ProcessInfo.processInfo.processIdentifier), url.path
        ]
        try process.run()
    }
}

extension String {
    func isNewer(than version: String) -> Bool {
        compare(version, options: .numeric) == .orderedDescending
    }
}
