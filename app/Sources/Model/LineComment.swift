import Foundation

/// Comentar y descomentar las líneas elegidas.
enum LineComment {
    /// Si todas están comentadas, las descomenta.
    static func toggled(_ lines: String, marker: String = "--") -> String {
        let parts = lines.components(separatedBy: "\n")
        let filled = parts.filter { !$0.trimmed.isEmpty }
        let isCommented = !filled.isEmpty && filled.allSatisfy { $0.trimmed.hasPrefix(marker) }
        return parts
            .map { line in
                if line.trimmed.isEmpty { return line }
                return isCommented ? uncommented(line, marker: marker) : marker + " " + line
            }
            .joined(separator: "\n")
    }

    private static func uncommented(_ line: String, marker: String) -> String {
        guard let range = line.range(of: marker) else { return line }
        let rest = line[range.upperBound...]
        return String(line[..<range.lowerBound] + (rest.hasPrefix(" ") ? rest.dropFirst() : rest))
    }
}
