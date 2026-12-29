import Foundation

/// Un texto guardado que puede ser un JSON. Si está en una sola línea se muestra
/// con sangría, pero se vuelve a guardar en una: así lo escriben las aplicaciones
/// y en Redis los espacios también ocupan memoria.
struct JSONText {
    let stored: String
    let shown: String
    let isJSON: Bool

    init(_ stored: String) {
        let isStructure = ["{", "["].contains(stored.trimmed.first)
        let formatted = isStructure ? try? formatJson(text: stored) : nil
        let isInOneLine = !stored.trimmed.contains(where: \.isNewline)
        self.stored = stored
        isJSON = formatted != nil
        shown = isInOneLine ? formatted ?? stored : stored
    }

    /// Lo que hay que guardar. Sin cambios, es el original tal cual.
    func stored(from edited: String) -> String {
        if edited == shown { return stored }
        guard shown != stored else { return edited }
        return (try? compactJson(text: edited)) ?? edited
    }
}
