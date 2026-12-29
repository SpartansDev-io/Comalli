import Foundation

/// De dónde salen las versiones nuevas y cómo se deja lista una para instalar.
protocol ReleaseSource: Sendable {
    /// Falso en las copias compiladas en local, que no pueden comprobar una descarga.
    func canUpdate() async -> Bool
    func latestVersion() async throws -> String
    /// Descarga y verifica la última versión. Devuelve la app lista para reemplazar.
    func prepareUpdate() async throws -> URL
}

enum UpdateError: LocalizedError {
    case unavailable
    case unpackFailed
    case untrusted
    case notNewer
    case notWritable(String)

    var errorDescription: String? {
        switch self {
        case .unavailable: "No se pudo consultar la última versión en GitHub."
        case .unpackFailed: "No se pudo descomprimir la descarga."
        case .untrusted: "La descarga no tiene la misma firma que esta app. No se instaló nada."
        case .notNewer: "La descarga no es más reciente que la versión instalada."
        case .notWritable(let folder): "No hay permiso para escribir en \(folder)."
        }
    }
}

private struct Release: Decodable {
    let tagName: String
}

/// Los Releases públicos del repositorio.
struct GitHubReleases: ReleaseSource {
    private static let latest = "repos/SpartansDev-io/Comalli/releases/latest"
    private static let archive = "SpartansDev-io/Comalli/releases/latest/download/Comalli.zip"

    let installedApp: InstalledApp

    func canUpdate() async -> Bool {
        installedApp.hasCertificate
    }

    func latestVersion() async throws -> String {
        let data = try await contents(of: "https://api.github.com/\(Self.latest)") {
            try await URLSession.shared.data(for: $0)
        }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let tag = try decoder.decode(Release.self, from: data).tagName
        return tag.hasPrefix("v") ? String(tag.dropFirst()) : tag
    }

    func prepareUpdate() async throws -> URL {
        let folder = try installedApp.makeStagingFolder()
        do {
            let archive = folder.appending(path: "Comalli.zip")
            let download = try await contents(of: "https://github.com/\(Self.archive)") {
                try await URLSession.shared.download(for: $0)
            }
            try FileManager.default.moveItem(at: download, to: archive)
            try await Self.unpack(archive, into: folder)
            let candidate = folder.appending(path: "Comalli.app")
            try installedApp.checkCanBeReplaced(by: candidate)
            return candidate
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw error
        }
    }

    private func contents<Value>(
        of address: String,
        using load: (URLRequest) async throws -> (Value, URLResponse)
    ) async throws -> Value {
        guard let url = URL(string: address) else { throw UpdateError.unavailable }
        let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        let (value, response) = try await load(request)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw UpdateError.unavailable }
        return value
    }

    private static func unpack(_ archive: URL, into folder: URL) async throws {
        let process = Process()
        process.executableURL = URL(filePath: "/usr/bin/ditto")
        process.arguments = ["-x", "-k", archive.path, folder.path]
        let status = try await withCheckedThrowingContinuation { continuation in
            process.terminationHandler = { continuation.resume(returning: $0.terminationStatus) }
            do {
                try process.run()
            } catch {
                continuation.resume(throwing: error)
            }
        }
        guard status == 0 else { throw UpdateError.unpackFailed }
    }
}
