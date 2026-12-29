import Foundation

struct Completion: Equatable, Sendable {
    enum Kind: Sendable {
        case column
        case table
        case keyword
    }

    let text: String
    let kind: Kind
    let detail: String
}

struct CompletionList: Equatable, Sendable {
    /// Lo ya escrito, que se reemplaza al aceptar.
    let range: NSRange
    let items: [Completion]
}

/// Sugiere columnas, tablas y palabras clave según lo escrito antes del cursor.
struct CompletionEngine {
    private static let limit = 50
    private static let minimumPrefix = 2

    let tables: [TableInfo]
    let engine: DatabaseEngine

    /// - Parameter isManual: el usuario pidió sugerencias, así que se muestran
    ///   aunque no haya escrito nada.
    func completions(in text: String, at location: Int, isManual: Bool) -> CompletionList? {
        guard engine != .redis,
              let cursor = Range(NSRange(location: location, length: 0), in: text)?.lowerBound
        else { return nil }
        let typed = Self.trailingWord(of: text[..<cursor])
        let range = NSRange(typed.startIndex..<cursor, in: text)
        let qualifier = Self.qualifier(before: typed.startIndex, in: text)
        // En MongoDB, tras un punto va un método o un campo anidado.
        guard engine != .mongodb || qualifier == nil else { return nil }
        guard isManual || qualifier != nil || typed.count >= Self.minimumPrefix else { return nil }

        let statement = SQLText.statement(in: text, at: location, engine: engine) ?? text
        let candidates = if let qualifier {
            columns(of: tablesNamed(qualifier, in: statement)) + tables(inSchema: qualifier)
        } else {
            unqualifiedCandidates(for: statement)
        }
        let items = Self.rank(candidates, typed: typed)
        return items.isEmpty ? nil : CompletionList(range: range, items: items)
    }

    private func unqualifiedCandidates(for statement: String) -> [Completion] {
        guard engine.dialect != nil else { return columns(of: tables) }
        let mentioned = Set(Self.words(of: statement).map { $0.lowercased() })
        let used = tables.filter { mentioned.contains($0.name.lowercased()) }
        return columns(of: used)
            + tables.map { Completion(text: identifier($0), kind: .table, detail: "tabla") }
            + sqlKeywords().map { Completion(text: $0, kind: .keyword, detail: "") }
    }

    private func columns(of tables: [TableInfo]) -> [Completion] {
        var seen = Set<String>()
        return tables.flatMap(\.columns)
            .filter { seen.insert($0.name).inserted }
            .map { Completion(text: identifier($0.name), kind: .column, detail: $0.dataType) }
    }

    private func identifier(_ name: String) -> String {
        engine.dialect.map { SQLText.identifier(name, dialect: $0) } ?? name
    }

    private func identifier(_ table: TableInfo) -> String {
        engine.dialect.map { SQLText.identifier(table, dialect: $0) } ?? table.name
    }

    private func tables(inSchema schema: String) -> [Completion] {
        tables.filter { $0.schema?.caseInsensitiveCompare(schema) == .orderedSame }
            .map { Completion(text: identifier($0.name), kind: .table, detail: "tabla") }
    }

    /// El calificador puede ser la tabla o un alias, como en `pedidos AS p`.
    private func tablesNamed(_ qualifier: String, in statement: String) -> [TableInfo] {
        let isQualifier = { (word: String) in word.caseInsensitiveCompare(qualifier) == .orderedSame }
        let words = Self.words(of: statement)
        return tables.filter { table in
            isQualifier(table.name) || words.indices.contains { index in
                guard words[index].caseInsensitiveCompare(table.name) == .orderedSame else {
                    return false
                }
                let next = words.dropFirst(index + 1)
                let alias = next.first?.uppercased() == "AS" ? next.dropFirst().first : next.first
                return alias.map(isQualifier) == true
            }
        }
    }
}

// MARK: - Texto

extension CompletionEngine {
    static func isWord(_ character: Character) -> Bool {
        character.isLetter || character.isNumber || character == "_" || character == "$"
    }

    private static func trailingWord(of text: Substring) -> Substring {
        let start = text.lastIndex { !isWord($0) }.map(text.index(after:)) ?? text.startIndex
        return text[start...]
    }

    private static func qualifier(before index: String.Index, in text: String) -> String? {
        let before = text[..<index]
        guard before.last == "." else { return nil }
        let isQuoted = ["`", "\""].contains(before.dropLast().last)
        let name = isQuoted ? before.dropLast(2) : before.dropLast()
        return String(trailingWord(of: name)).nilIfEmpty
    }

    private static func words(of text: String) -> [String] {
        text.split { !isWord($0) }.map(String.init)
    }

    /// Primero lo que empieza igual y luego lo que solo lo contiene.
    private static func rank(_ candidates: [Completion], typed: Substring) -> [Completion] {
        guard !typed.isEmpty else { return Array(candidates.prefix(limit)) }
        let typed = typed.lowercased()
        let matches = candidates.map { ($0, $0.text.lowercased()) }.filter { $0.1.contains(typed) }
        let starting = matches.filter { $0.1.hasPrefix(typed) }
        let containing = matches.filter { !$0.1.hasPrefix(typed) && $0.0.kind != .keyword }
        return (starting + containing).prefix(limit).map(\.0)
    }
}
