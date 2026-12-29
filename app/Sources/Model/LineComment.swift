import Foundation

/// Comentar y descomentar las líneas elegidas.
enum LineComment {
    /// Si todas están comentadas, las descomenta.
    static func toggled(_ lines: String) -> String {
        let parts = lines.components(separatedBy: "\n")
        let filled = parts.filter { !$0.trimmed.isEmpty }
        let isCommented = !filled.isEmpty && filled.allSatisfy { $0.trimmed.hasPrefix("--") }
        return parts
            .map { line in
                if line.trimmed.isEmpty { return line }
                return isCommented ? uncommented(line) : "-- " + line
            }
            .joined(separator: "\n")
    }

    private static func uncommented(_ line: String) -> String {
        guard let marker = line.range(of: "--") else { return line }
        let rest = line[marker.upperBound...]
        return String(line[..<marker.lowerBound] + (rest.hasPrefix(" ") ? rest.dropFirst() : rest))
    }
}
