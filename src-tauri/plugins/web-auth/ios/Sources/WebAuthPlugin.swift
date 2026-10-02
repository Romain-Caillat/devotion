// access/sign-in-from-app — the system sign-in sheet for the iOS app.
// See src/lib.rs for why it exists and what it may do.

import AuthenticationServices
import SwiftRs
import Tauri
import UIKit
import WebKit

struct AuthenticateArgs: Decodable {
  let url: String
  let callbackScheme: String
}

class WebAuthPlugin: Plugin, ASWebAuthenticationPresentationContextProviding {
  private weak var webview: WKWebView?
  // Held while the sheet is open: a session nobody keeps is closed.
  private var session: ASWebAuthenticationSession?

  @objc public override func load(webview: WKWebView) {
    self.webview = webview
  }

  @objc public func authenticate(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(AuthenticateArgs.self)
    // The server's own page only, over HTTPS; the return scheme is the
    // app's, and nothing else is caught.
    guard let url = URL(string: args.url), url.scheme == "https", url.host != nil else {
      invoke.reject("the sign-in page must be an https address", code: "INVALID_URL")
      return
    }
    guard args.callbackScheme == "devotion" else {
      invoke.reject("unexpected return scheme", code: "INVALID_SCHEME")
      return
    }
    DispatchQueue.main.async {
      guard self.session == nil else {
        invoke.reject("a sign-in sheet is already open", code: "BUSY")
        return
      }
      let session = ASWebAuthenticationSession(url: url, callbackURLScheme: args.callbackScheme) {
        [weak self] callback, error in
        self?.session = nil
        if let callback = callback {
          invoke.resolve(["url": callback.absoluteString])
        } else if let error = error as? ASWebAuthenticationSessionError,
          error.code == .canceledLogin
        {
          invoke.reject("cancelled", code: "CANCELLED")
        } else {
          invoke.reject("the sign-in sheet failed", code: "FAILED")
        }
      }
      session.presentationContextProvider = self
      // No cookie shared with Safari: every sign-in is a fresh passkey.
      session.prefersEphemeralWebBrowserSession = true
      self.session = session
      if !session.start() {
        self.session = nil
        invoke.reject("the sign-in sheet could not open", code: "FAILED")
      }
    }
  }

  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    return webview?.window ?? ASPresentationAnchor()
  }
}

@_cdecl("init_plugin_web_auth")
func initPlugin() -> Plugin {
  return WebAuthPlugin()
}
