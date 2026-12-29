import Foundation

extension QueryRequest {
    /// Cada ejecución lleva su propio id para poder cancelarla.
    init(
        text: String,
        target: String?,
        cursor: String? = nil,
        transaction: TransactionMode = .current,
        refinement: Refinement = .none
    ) {
        self.init(
            id: UUID().uuidString,
            text: text,
            target: target,
            cursor: cursor,
            transaction: transaction,
            refinement: refinement
        )
    }

    func requiringTransaction() -> QueryRequest {
        QueryRequest(
            id: id,
            text: text,
            target: target,
            cursor: cursor,
            transaction: .required,
            refinement: refinement
        )
    }
}

extension Refinement {
    static let none = Refinement(filters: [], sort: nil)
}
