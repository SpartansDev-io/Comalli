import AppKit

enum CodeSyntax: Equatable {
    case sql(SqlDialect)
    case json
    /// Un filtro o comandos de la consola.
    case mongo
}

@MainActor
enum SyntaxHighlighter {
    /// Un texto más largo, como un volcado pegado, se edita sin colores ni
    /// sugerencias para que escribir siga siendo inmediato.
    static let maximumLength = 50_000

    static func highlight(_ textView: NSTextView, syntax: CodeSyntax) {
        guard let storage = textView.textStorage, storage.length <= maximumLength else { return }
        storage.beginEditing()
        storage.addAttribute(
            .foregroundColor,
            value: NSColor.labelColor,
            range: NSRange(location: 0, length: storage.length)
        )
        for span in spans(of: storage.string, syntax: syntax) {
            let color = color(of: span.kind, syntax: syntax)
            storage.addAttribute(.foregroundColor, value: color, range: NSRange(span))
        }
        storage.endEditing()
    }

    private static func spans(of text: String, syntax: CodeSyntax) -> [TextSpan] {
        switch syntax {
        case .sql(let dialect): highlightSql(text: text, dialect: dialect)
        case .json: highlightJson(text: text)
        case .mongo: highlightMongo(text: text)
        }
    }

    private static func color(of kind: SyntaxKind, syntax: CodeSyntax) -> NSColor {
        switch syntax {
        case .sql: sqlColor(of: kind)
        case .json, .mongo: JSONPalette.color(of: kind)
        }
    }

    private static func sqlColor(of kind: SyntaxKind) -> NSColor {
        switch kind {
        case .keyword: .systemPink
        case .text: .systemRed
        case .number: .systemBlue
        case .comment: .secondaryLabelColor
        case .identifier: JSONPalette.color(of: .key)
        default: .labelColor
        }
    }
}

/// Los colores de los temas claro y oscuro de VS Code.
@MainActor
enum JSONPalette {
    private static let key = adaptive(light: 0x0451A5, dark: 0x9CDCFE)
    private static let text = adaptive(light: 0xA31515, dark: 0xCE9178)
    private static let number = adaptive(light: 0x098658, dark: 0xB5CEA8)
    private static let constant = adaptive(light: 0x0000FF, dark: 0x569CD6)
    private static let brackets = [
        adaptive(light: 0x0431FA, dark: 0xFFD700),
        adaptive(light: 0x319331, dark: 0xDA70D6),
        adaptive(light: 0x7B3814, dark: 0x179FFF)
    ]

    static func color(of kind: SyntaxKind) -> NSColor {
        switch kind {
        case .key: key
        case .text: text
        case .number: number
        case .keyword: constant
        case .bracket(let level): brackets[Int(level) % brackets.count]
        case .unmatchedBracket: .systemRed
        case .comment: .secondaryLabelColor
        default: .labelColor
        }
    }

    private static func adaptive(light: Int, dark: Int) -> NSColor {
        let (light, dark) = (color(light), color(dark))
        return NSColor(name: nil) { appearance in
            appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light
        }
    }

    private static func color(_ hex: Int) -> NSColor {
        let channel = { (shift: Int) in CGFloat((hex >> shift) & 0xFF) / 255 }
        return NSColor(srgbRed: channel(16), green: channel(8), blue: channel(0), alpha: 1)
    }
}
