import AppKit
import Observation

/// Avisa de versiones nuevas y las instala al reiniciar la app.
@MainActor
@Observable
final class Updater {
    enum State: Equatable {
        case idle
        case available(String)
        case installing
    }

    private(set) var state = State.idle
    /// Resultado de una acción del usuario. Las revisiones automáticas no interrumpen.
    var message: String?

    private let app: InstalledApp
    private let source: any ReleaseSource
    private let quit: @MainActor () -> Void
    private var preparedApp: URL?

    init(
        app: InstalledApp,
        source: any ReleaseSource,
        quit: @escaping @MainActor () -> Void
    ) {
        self.app = app
        self.source = source
        self.quit = quit
    }

    static func live() -> Updater {
        let app = InstalledApp.current
        return Updater(
            app: app,
            source: GitHubReleases(installedApp: app),
            // Desde el ciclo de eventos: dentro de una tarea, `terminate` bloquearía la
            // que tiene que responderle y la app no saldría nunca.
            quit: { RunLoop.main.perform { MainActor.assumeIsolated { NSApp.terminate(nil) } } }
        )
    }

    /// Al abrir y una vez al día. Sin red no pasa nada: se intenta en la siguiente.
    func checkPeriodically() async {
        while await source.canUpdate(), !Task.isCancelled {
            try? await refresh()
            try? await Task.sleep(for: .seconds(24 * 60 * 60))
        }
    }

    func checkNow() async {
        guard await source.canUpdate() else {
            message = "Esta copia se compiló en local y no se actualiza sola."
            return
        }
        do {
            try await refresh()
            if state == .idle {
                message = "Tienes la última versión: \(app.version)."
            }
        } catch {
            message = error.localizedDescription
        }
    }

    /// Descarga la versión nueva y pide salir. El reemplazo ocurre al terminar, por si
    /// el usuario cancela la salida para no perder cambios.
    func install() async {
        guard case .available = state else { return }
        let offer = state
        state = .installing
        do {
            preparedApp = try await source.prepareUpdate()
            quit()
        } catch {
            state = offer
            message = error.localizedDescription
        }
    }

    /// La salida se canceló: la actualización se vuelve a ofrecer.
    func quitWasCancelled() async {
        guard let preparedApp else { return }
        self.preparedApp = nil
        state = .idle
        try? FileManager.default.removeItem(at: preparedApp.deletingLastPathComponent())
        try? await refresh()
    }

    /// Las contraseñas se leen antes del reemplazo: después, macOS ya no reconoce a
    /// este proceso como la app que las guardó.
    func finishBeforeExit(passwords: () async -> [UUID: String]) async throws {
        guard let preparedApp else { return }
        try await app.replace(with: preparedApp, passwords: passwords())
        try app.reopenAfterExit()
    }

    private func refresh() async throws {
        guard state != .installing else { return }
        let latest = try await source.latestVersion()
        // Pudo empezar a instalarse mientras respondía el servidor.
        guard state != .installing else { return }
        state = latest.isNewer(than: app.version) ? .available(latest) : .idle
    }
}
