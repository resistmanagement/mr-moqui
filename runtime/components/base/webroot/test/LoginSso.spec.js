/*
 * This software is in the public domain under CC0 1.0 Universal plus a
 * Grant of Patent License.
 *
 * To the extent possible under law, the author(s) have dedicated all
 * copyright and related and neighboring rights to this software to the
 * public domain worldwide. This software is distributed without any
 * warranty.
 *
 * You should have received a copy of the CC0 Public Domain Dedication
 * along with this software (see the LICENSE.md file). If not, see
 * <http://creativecommons.org/publicdomain/zero/1.0/>.
 */

// The Login screen's SSO tab: each enabled provider is a link to /sso/login, not a form (the page's form-action 'self'
// has a browser refuse a form that redirects to the provider, so its button did nothing), Google's has Google's button,
// and user-facade/login@initial-tab sso puts the tab first and opens it, but not while a password sign-in goes on.
// Run: ./moq test webroot --spec LoginSso
const WEBROOT = "component://webroot/screen/webroot.xml"
const FLOW = "moqui.security.sso.AuthFlow", OIDC = "moqui.security.sso.OidcFlow"

/** The login page as nobody sees it. */
function loginPage(parameters) {
    if (ec.user.userId) ec.user.logoutUser()
    try {
        const out = ec.screen.makeTest().rootScreen(WEBROOT).render("Login", parameters || {}, null)
        const text = String(out.output || "")
        const tabs = Array.from(text.matchAll(/<li><a href="#(\w+)">/g)).map((match) => match[1]).join()
        const start = text.indexOf('<section id="sso"')
        return {tabs, opens: (text.match(/data-initial-tab="([^"]*)"/) || [])[1],
            sso: start < 0 ? "" : text.slice(start, text.indexOf("</section>", start))}
    } finally {
        ec.message.clearErrors()
    }
}
const withTab = (tab, work) => withConf("user-facade/login@initial-tab", tab, work)
/** Writes with authorization off, and on again for the page itself. */
const asSystem = (work) => {
    const wasDisabled = ec.artifactExecution.disableAuthz()
    try { return work() } finally { if (!wasDisabled) ec.artifactExecution.enableAuthz() }
}
const add = (authFlowId, description, clientTypeEnumId) => asSystem(() => {
    ec.entity.makeValue(FLOW).setAll({authFlowId, authFlowTypeEnumId: "AftOidc", description, sequenceNum: 1, disabled: "N"})
        .createOrUpdate()
    ec.entity.makeValue(OIDC).setAll({authFlowId, clientTypeEnumId, clientId: "test"}).createOrUpdate()
})
const remove = (...ids) => asSystem(() => ids.forEach((id) => [OIDC, FLOW].forEach((name) =>
    ec.entity.find(name).condition("authFlowId", id).deleteAll())))

feature("the SSO tab links to each provider, and initial-tab sso opens the login page on it", {
    when() {
        const out = {none: withTab("sso", () => loginPage())}
        try {
            add("LS_GOOGLE", "Our Google", "OctGoogle")
            add("LS_OTHER", "Our <Keycloak>", "OctKeycloak")
            out.login = withTab("login", () => loginPage())
            out.sso = withTab("sso", () => loginPage())
            out.asked = withTab("sso", () => loginPage({initialTab: "reset"}))
        } finally {
            remove("LS_GOOGLE", "LS_OTHER")
        }
        return out
    },
    then({none, login, sso, asked}) {
        none.tabs == "login,reset,change"
        none.opens == "login"
        login.tabs == "login,sso,reset,change"
        login.opens == "login"
        sso.tabs == "sso,login,reset,change"
        sso.opens == "#sso"
        asked.opens == "#reset"
        !sso.sso.includes("<form")
        sso.sso.includes('href="/sso/login?authFlowId=LS_GOOGLE"')
        sso.sso.includes('href="/sso/login?authFlowId=LS_OTHER"')
        sso.sso.includes("Continue with Google") && !sso.sso.includes("Our Google")
        sso.sso.split("google-signin").length == 2
        sso.sso.includes("Our &lt;Keycloak&gt;")
    },
})
