import Foundation

enum ProjectError: LocalizedError, Equatable {
    case emptyName
    case alreadyExists(String)

    var errorDescription: String? {
        switch self {
        case .emptyName: "El proyecto necesita un nombre."
        case .alreadyExists(let name): "Ya existe el proyecto «\(name)»."
        }
    }
}

extension ConnectionLibrary {
    /// Los que tienen conexiones y los creados que siguen vacíos.
    var projects: [String] {
        let used = profiles.map(\.project.trimmed).filter { !$0.isEmpty }
        return Set(used).union(createdProjects)
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    /// Devuelve el nombre sin los espacios sobrantes.
    @discardableResult
    func createProject(named name: String) async throws -> String {
        let name = try availableName(name, replacing: nil)
        try await replaceProjects(with: createdProjects + [name])
        return name
    }

    func renameProject(_ project: String, to newName: String) async throws {
        let name = try availableName(newName, replacing: project)
        var updated = profiles
        for index in updated.indices where updated[index].project.trimmed == project {
            updated[index].project = name
        }
        // Primero el proyecto: si falla lo segundo, solo queda una carpeta vacía.
        try await replaceProjects(with: createdProjects.filter { $0 != project } + [name])
        try await replaceProfiles(with: updated)
    }

    /// Solo quita la carpeta: un proyecto con conexiones se sigue mostrando.
    func removeEmptyProject(_ project: String) async {
        await reportingErrors {
            try await replaceProjects(with: createdProjects.filter { $0 != project })
        }
    }

    /// «tienda» y «Tienda» serían dos carpetas casi iguales.
    private func availableName(_ name: String, replacing current: String?) throws -> String {
        let name = name.trimmed
        guard !name.isEmpty else { throw ProjectError.emptyName }
        let existing = projects.first { project in
            project != current && project.compare(
                name,
                options: [.caseInsensitive, .diacriticInsensitive]
            ) == .orderedSame
        }
        if let existing { throw ProjectError.alreadyExists(existing) }
        return name
    }
}
