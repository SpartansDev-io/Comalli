import Foundation
import Security

/// Comprueba quién firmó una app.
enum CodeSignature {
    static func staticCode(at url: URL) throws -> SecStaticCode {
        var code: SecStaticCode?
        guard SecStaticCodeCreateWithPath(url as CFURL, [], &code) == errSecSuccess, let code else {
            throw UpdateError.untrusted
        }
        return code
    }

    static func hasCertificate(_ code: SecStaticCode) -> Bool {
        var information: CFDictionary?
        let flags = SecCSFlags(rawValue: kSecCSSigningInformation)
        guard SecCodeCopySigningInformation(code, flags, &information) == errSecSuccess else { return false }
        let certificates = (information as? [CFString: Any])?[kSecCodeInfoCertificates] as? [SecCertificate]
        return certificates?.isEmpty == false
    }

    /// El requisito designado incluye el identificador y el certificado de la app.
    static func check(_ candidate: URL, matchesSignerOf trusted: URL) throws {
        var requirement: SecRequirement?
        let trustedCode = try staticCode(at: trusted)
        guard hasCertificate(trustedCode),
              SecCodeCopyDesignatedRequirement(trustedCode, [], &requirement) == errSecSuccess,
              let requirement else {
            throw UpdateError.untrusted
        }
        let flags = SecCSFlags(
            rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate
        )
        guard SecStaticCodeCheckValidity(try staticCode(at: candidate), flags, requirement) == errSecSuccess else {
            throw UpdateError.untrusted
        }
    }
}
