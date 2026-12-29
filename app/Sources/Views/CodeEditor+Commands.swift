import AppKit

/// Órdenes del menú. Pasan por el editor de texto para que se puedan deshacer.
extension FocusReportingTextView {
    @objc func toggleLineComment(_ sender: Any?) {
        guard isEditable else { return }
        let text = string as NSString
        var range = text.lineRange(for: selectedRange())
        // Sin el salto final, que no es parte de la última línea.
        if range.length > 0, text.substring(with: range).hasSuffix("\n") {
            range.length -= 1
        }
        replace(range, with: LineComment.toggled(text.substring(with: range)))
    }

    /// Da formato a la selección o a todo. Un JSON se reconoce por cómo empieza.
    @objc func formatText(_ sender: Any?) {
        guard isEditable, let dialect = dialect?() else { return }
        let selection = selectedRange()
        let range = selection.length > 0 ? selection : NSRange(location: 0, length: (string as NSString).length)
        let text = (string as NSString).substring(with: range)
        let isJSON = text.trimmed.hasPrefix("{") || text.trimmed.hasPrefix("[")
        guard let formatted = isJSON ? try? formatJson(text: text) : formatSql(text: text, dialect: dialect)
        else { return NSSound.beep() }
        replace(range, with: formatted)
    }

    private func replace(_ range: NSRange, with text: String) {
        insertText(text, replacementRange: range)
        setSelectedRange(NSRange(location: range.location, length: (text as NSString).length))
    }
}
