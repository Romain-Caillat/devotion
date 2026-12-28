// access/unlock-in-installed-app — Touch ID on the Mac, Face ID on the
// iPhone: a value sealed to a Secure Enclave key that only computes after a biometric check. Built
// and linked by build.rs, called from src/touch_id.rs.

import CryptoKit
import Foundation
import LocalAuthentication
import Security

private typealias EnclaveKey = SecureEnclave.P256.KeyAgreement.PrivateKey

private struct Sealed: Codable {
  /// The Enclave's own encrypted form of the key: useless on another device.
  let enclaveKey: Data
  let ephemeralPublicKey: Data
  let box: Data
}

private struct Unavailable: Error {}

// The results src/touch_id.rs reads.
private let ok: Int32 = 0
private let cancelled: Int32 = 1
private let unavailable: Int32 = 2

private func wrappingKey(_ secret: SharedSecret) -> SymmetricKey {
  secret.hkdfDerivedSymmetricKey(
    using: SHA256.self, salt: Data(), sharedInfo: Data("devotion/touch-id/v1".utf8),
    outputByteCount: 32)
}

private func sealed(_ value: Data) throws -> Data {
  guard SecureEnclave.isAvailable,
    LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil),
    // `biometryCurrentSet`: a new fingerprint or face ends this copy.
    let access = SecAccessControlCreateWithFlags(
      nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
      [.privateKeyUsage, .biometryCurrentSet], nil)
  else { throw Unavailable() }
  let key = try EnclaveKey(accessControl: access)
  let ephemeral = P256.KeyAgreement.PrivateKey()
  let secret = try ephemeral.sharedSecretFromKeyAgreement(with: key.publicKey)
  guard let box = try AES.GCM.seal(value, using: wrappingKey(secret)).combined else {
    throw Unavailable()
  }
  return try JSONEncoder().encode(
    Sealed(
      enclaveKey: key.dataRepresentation,
      ephemeralPublicKey: ephemeral.publicKey.x963Representation, box: box))
}

private func opened(_ data: Data, reason: String) throws -> Data {
  let state = try JSONDecoder().decode(Sealed.self, from: data)
  let context = LAContext()
  context.localizedReason = reason
  let key = try EnclaveKey(
    dataRepresentation: state.enclaveKey, authenticationContext: context)
  let ephemeral = try P256.KeyAgreement.PublicKey(x963Representation: state.ephemeralPublicKey)
  // The Touch ID or Face ID prompt appears here: the Enclave refuses to compute without it.
  let secret = try key.sharedSecretFromKeyAgreement(with: ephemeral)
  return try AES.GCM.open(AES.GCM.SealedBox(combined: state.box), using: wrappingKey(secret))
}

/// Runs `work` and copies its result into `out`, whose size `outLen`
/// holds on entry and the written size on return.
private func answer(
  _ out: UnsafeMutablePointer<UInt8>, _ outLen: UnsafeMutablePointer<Int>,
  _ work: () throws -> Data
) -> Int32 {
  do {
    let data = try work()
    guard data.count <= outLen.pointee else { return unavailable }
    data.copyBytes(to: out, count: data.count)
    outLen.pointee = data.count
    return ok
  } catch {
    let detail = error as NSError
    let cancels = [LAError.Code.userCancel, .systemCancel, .appCancel].map { $0.rawValue }
    if detail.domain == LAError.errorDomain, cancels.contains(detail.code) { return cancelled }
    // The raw code says which permission or signing is missing. No secret in it.
    NSLog("devotion touch-id: %@ %ld", detail.domain, detail.code)
    return unavailable
  }
}

@_cdecl("devotion_touch_id_seal")
public func devotionTouchIdSeal(
  _ value: UnsafePointer<UInt8>, _ valueLen: Int,
  _ out: UnsafeMutablePointer<UInt8>, _ outLen: UnsafeMutablePointer<Int>
) -> Int32 {
  answer(out, outLen) { try sealed(Data(bytes: value, count: valueLen)) }
}

@_cdecl("devotion_touch_id_open")
public func devotionTouchIdOpen(
  _ state: UnsafePointer<UInt8>, _ stateLen: Int, _ reason: UnsafePointer<CChar>,
  _ out: UnsafeMutablePointer<UInt8>, _ outLen: UnsafeMutablePointer<Int>
) -> Int32 {
  answer(out, outLen) {
    try opened(Data(bytes: state, count: stateLen), reason: String(cString: reason))
  }
}
