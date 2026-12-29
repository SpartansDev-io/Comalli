import Foundation
import Observation

/// Pestañas abiertas de una conexión, tal como se guardan.
struct SavedWorkspace: Codable, Equatable, Sendable {
    var tabs: [SavedTab] = []
    var selectedTabID: UUID?
}

/// Editor de una conexión: sus pestañas y el esquema que comparten.
@MainActor
@Observable
final class Workspace {
    private(set) var profile: ConnectionProfile
    private(set) var tabs: [QueryTab] = []
    var selectedTabID: UUID?
    private(set) var targets: [String] = []
    /// Tablas por base de datos. Se leen una vez y se olvidan si cambian.
    private(set) var schemas: [String: [TableInfo]] = [:]
    private(set) var isInTransaction = false
    /// Cambia con cada consulta: la inactividad deshace la transacción.
    private(set) var activity = 0
    var errorMessage: String?
    private weak var library: ConnectionLibrary?

    init(profile: ConnectionProfile, saved: SavedWorkspace?, library: ConnectionLibrary) {
        self.profile = profile
        self.library = library
        tabs = (saved?.tabs ?? []).map { QueryTab($0, workspace: self) }
        selectedTabID = saved?.selectedTabID
        if tabs.isEmpty {
            openTab(text: profile.engine.initialQuery)
        }
    }

    var selectedTab: QueryTab? {
        tabs.first { $0.id == selectedTabID } ?? tabs.first
    }

    var snapshot: SavedWorkspace {
        SavedWorkspace(tabs: tabs.map(\.saved), selectedTabID: selectedTab?.id)
    }

    /// El texto que pone una contraseña no llega al disco.
    var saved: SavedWorkspace {
        var saved = snapshot
        for index in saved.tabs.indices where holdsCredentials(saved.tabs[index].text) {
            saved.tabs[index].text = ""
        }
        return saved
    }

    func tables(for tab: QueryTab) -> [TableInfo] {
        tab.target.flatMap { schemas[$0] } ?? []
    }

    func openTab(text: String = "", target: String? = nil) {
        let saved = SavedTab(text: text, target: target ?? selectedTab?.target)
        tabs.append(QueryTab(saved, workspace: self))
        selectedTabID = saved.id
    }

    func close(_ tab: QueryTab) {
        guard tabs.count > 1, let index = tabs.firstIndex(where: { $0.id == tab.id }) else { return }
        let wasSelected = selectedTab?.id == tab.id
        tab.cancel()
        tabs.remove(at: index)
        if wasSelected {
            selectedTabID = tabs[min(index, tabs.count - 1)].id
        }
    }

    func update(_ profile: ConnectionProfile) {
        self.profile = profile
        targets = []
        schemas = [:]
    }

    func holdsCredentials(_ text: String) -> Bool {
        profile.engine == .mysql && sqlMentionsCredentials(text: text)
    }
}

// MARK: - Servidor

extension Workspace {
    func loadTargets() async {
        do {
            targets = try await library?.targets(of: profile) ?? []
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
        tabs.forEach(ensureTarget)
    }

    func loadTargetsIfNeeded(for tab: QueryTab) async throws {
        if targets.isEmpty && profile.engine != .redis {
            targets = try await library?.targets(of: profile) ?? []
        }
        ensureTarget(of: tab)
    }

    /// Sin el esquema el editor funciona igual, solo que sin autocompletar.
    func loadSchema(of target: String?) async {
        guard let target, schemas[target] == nil, let library else { return }
        schemas[target] = try? await library.describe(target, on: profile)
    }

    func query(_ request: QueryRequest) async throws -> QueryPage {
        guard let library else { throw ConnectionError.NotConnected }
        do {
            // Si la transacción que se ve en pantalla ya venció, el núcleo rechaza la
            // consulta en lugar de guardarla sin confirmar.
            let request = isInTransaction ? request.requiringTransaction() : request
            let page = try await library.query(request, on: profile)
            await didUseConnection()
            return page
        } catch {
            let wasInTransaction = isInTransaction
            await didUseConnection()
            guard wasInTransaction && !isInTransaction, error as? ConnectionError != .TransactionLost
            else { throw error }
            throw ConnectionFailure(
                reason: error.localizedDescription + " Se deshizo la transacción que estaba abierta."
            )
        }
    }

    /// Un error, una cancelación o el tiempo pueden cerrar la transacción, así que
    /// el estado siempre se le pregunta al núcleo.
    func refreshTransaction() async {
        guard profile.engine == .mysql, let library else { return }
        isInTransaction = await library.hasOpenTransaction(profile)
    }

    func endTransaction(commit: Bool) async throws {
        guard let library else { return }
        do {
            try await library.endTransaction(profile, commit: commit)
            await refreshTransaction()
        } catch {
            await refreshTransaction()
            throw error
        }
    }

    private func didUseConnection() async {
        await refreshTransaction()
        activity += 1
    }

    func cancelQuery(id: String) {
        library?.cancelQuery(id: id)
    }

    func didExecute(_ query: String, target: String?) {
        if !holdsCredentials(query) {
            library?.history.record(query, target: target, connection: profile.id)
        }
        let changesSchema = ["CREATE", "ALTER", "DROP", "RENAME"].contains {
            query.trimmed.uppercased().hasPrefix($0)
        }
        if let target, changesSchema {
            schemas[target] = nil
        }
    }

    private func ensureTarget(of tab: QueryTab) {
        guard tab.target.map(targets.contains) != true else { return }
        tab.target = targets.first { $0 == profile.database }
            ?? targets.first { !profile.engine.isSystemTarget($0) }
            ?? targets.first
    }
}
