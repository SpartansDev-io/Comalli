import AppKit

@MainActor
enum SyntaxHighlighter {
    /// Un texto más largo, como un volcado pegado, se edita sin colores ni
    /// sugerencias para que escribir siga siendo inmediato.
    static let maximumLength = 50_000

    static func highlight(_ textView: NSTextView, dialect: SqlDialect) {
        guard let storage = textView.textStorage, storage.length <= maximumLength else { return }
        storage.beginEditing()
        storage.addAttribute(
            .foregroundColor,
            value: NSColor.labelColor,
            range: NSRange(location: 0, length: storage.length)
        )
        for span in highlightSql(text: storage.string, dialect: dialect) {
            storage.addAttribute(.foregroundColor, value: color(of: span.kind), range: NSRange(span))
        }
        storage.endEditing()
    }

    private static func color(of kind: SyntaxKind) -> NSColor {
        switch kind {
        case .keyword: .systemPink
        case .text: .systemRed
        case .number: .systemBlue
        case .comment: .secondaryLabelColor
        case .identifier: .systemTeal
        case .statement: .labelColor
        }
    }
}
