/// Acción que se puede buscar por nombre en la paleta de comandos.
struct PaletteItem: Identifiable {
    let id: String
    let title: String
    let detail: String
    let symbol: String
    let action: @MainActor () -> Void
}

enum PaletteSearch {
    private static let limit = 300

    static func results(for query: String, in items: [PaletteItem]) -> [PaletteItem] {
        let query = query.trimmed.lowercased()
        guard !query.isEmpty else { return Array(items.prefix(limit)) }
        let scored = items.enumerated().compactMap { index, item in
            score(of: item.title.lowercased(), for: query).map { (item: item, score: $0, index: index) }
        }
        return scored
            .sorted { ($0.score, $0.index) < ($1.score, $1.index) }
            .prefix(limit)
            .map(\.item)
    }

    /// Menor es mejor. Basta con que las letras aparezcan en orden: `pcl`
    /// encuentra `pedidos_cliente`.
    private static func score(of title: String, for query: String) -> Int? {
        if title.hasPrefix(query) { return 0 }
        if title.contains(query) { return 1 }
        var remaining = title[...]
        for character in query {
            guard let index = remaining.firstIndex(of: character) else { return nil }
            remaining = remaining[remaining.index(after: index)...]
        }
        return 2
    }
}
