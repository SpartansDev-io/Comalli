import AppKit

/// Órdenes del menú. Pasan por el editor de texto para que se puedan deshacer.
extension FocusReportingTextView {
    @objc func toggleLineComment(_ sender: Any?) {
        guard isEditable else { return }
        let text = string as NSString
        let marker = syntax?() == .mongo ? "//" : "--"
        var range = text.lineRange(for: selectedRange())
        // Sin el salto final, que no es parte de la última línea.
        if range.length > 0, text.substring(with: range).hasSuffix("\n") {
            range.length -= 1
        }
        replace(range, with: LineComment.toggled(text.substring(with: range), marker: marker))
    }

    /// Da formato a la selección o a todo. Entre SQL, un JSON se reconoce por cómo
    /// empieza.
    @objc func formatText(_ sender: Any?) {
        guard isEditable, let syntax = syntax?() else { return }
        let selection = selectedRange()
        let range = selection.length > 0 ? selection : NSRange(location: 0, length: (string as NSString).length)
        let text = (string as NSString).substring(with: range)
        guard let formatted = formatted(text, as: syntax) else { return NSSound.beep() }
        replace(range, with: formatted)
    }

    private func formatted(_ text: String, as syntax: CodeSyntax) -> String? {
        let startsLikeJSON = ["{", "["].contains(text.trimmed.first)
        guard case .sql(let dialect) = syntax, !startsLikeJSON else { return try? formatJson(text: text) }
        return formatSql(text: text, dialect: dialect)
    }

    private func replace(_ range: NSRange, with text: String) {
        insertText(text, replacementRange: range)
        setSelectedRange(NSRange(location: range.location, length: (text as NSString).length))
    }
}
