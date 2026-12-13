import XCTest
import GarageAppExtensionKit
@testable import GarageApp

final class AccessPresentationTests: XCTestCase {

    func testANewPolicyTakesTheFirstFreeName() {
        XCTAssertEqual(AccessPresentation.newName(existing: []), "policy")
        XCTAssertEqual(AccessPresentation.newName(existing: ["policy"]), "policy-2")
        XCTAssertEqual(AccessPresentation.newName(existing: ["policy", "policy-2"]), "policy-3")
    }

    func testTheTemplateBuildsOnTheBuiltInDecision() {
        XCTAssertTrue(AccessPresentation.template.hasPrefix("package garage.access\n"))
        XCTAssertTrue(AccessPresentation.template.contains("data.garage.access.rules.decision.boundaries"))
    }

    func testNamesAreWordsWithNoSlashAndNotTaken() {
        XCTAssertNil(AccessPresentation.nameProblem("no-mail", existing: [], original: nil))
        XCTAssertNotNil(AccessPresentation.nameProblem("", existing: [], original: nil))
        XCTAssertNotNil(AccessPresentation.nameProblem(" padded", existing: [], original: nil))
        XCTAssertNotNil(AccessPresentation.nameProblem("a/b", existing: [], original: nil))
        XCTAssertNotNil(AccessPresentation.nameProblem("taken", existing: ["taken"], original: nil))
        // Its own name is not taken by itself.
        XCTAssertNil(AccessPresentation.nameProblem("taken", existing: ["taken"], original: "taken"))
    }

    func testADraftKnowsWhenItChangedAndWhatItWasCalled() {
        let stored = GarageAccessPolicy(name: "no-mail", rego: "package x\n", enabled: true, updatedAt: "2026-11-24T18:00:00Z")
        var draft = AccessPolicyDraft(editing: stored)
        XCTAssertFalse(draft.isNew)
        XCTAssertFalse(draft.isDirty)
        XCTAssertNil(draft.renamedFrom)
        draft.rego += "y := 1\n"
        XCTAssertTrue(draft.isDirty)
        draft.name = "no-mail-2"
        XCTAssertEqual(draft.renamedFrom, "no-mail")
        XCTAssertEqual(draft.policy, GarageAccessPolicy(name: "no-mail-2", rego: "package x\ny := 1\n", enabled: true))

        let fresh = AccessPolicyDraft(newNamed: "policy")
        XCTAssertTrue(fresh.isNew)
        XCTAssertTrue(fresh.isDirty)
        XCTAssertEqual(fresh.rego, AccessPresentation.template)
    }

    func testATestResultReadsAsAVerdictAndAFilter() {
        let open = GarageAccessTestResult(callerKind: "app", transport: "grpc", targets: ["app"], seesEverything: true)
        XCTAssertEqual(AccessPresentation.verdict(open), "Sees every document")
        XCTAssertEqual(AccessPresentation.filterText(open), "none")
        XCTAssertEqual(AccessPresentation.decidedBy(open), "The built-in policy (your rules and defaults)")
        XCTAssertEqual(AccessPresentation.callerLine(open), "app over grpc")

        let held = GarageAccessTestResult(
            callerKind: "mcp",
            transport: "stdio",
            registrationName: "Claude",
            targets: ["mcp:r1"],
            policies: ["no-mail"],
            contentRules: [(name: "keys", pending: 3)],
            seesEverything: false,
            filterSQL: "NOT (d.corpus_class::text = ANY($1::text[]))",
            filterParams: [#"["communication"]"#]
        )
        XCTAssertEqual(AccessPresentation.callerLine(held), "mcp over stdio (Claude)")
        XCTAssertEqual(AccessPresentation.decidedBy(held), "no-mail")
        XCTAssertTrue(AccessPresentation.verdict(held).contains("3 documents not yet checked"))
        XCTAssertEqual(
            AccessPresentation.filterText(held),
            "NOT (d.corpus_class::text = ANY($1::text[]))\n$1 = [\"communication\"]"
        )
    }

    func testAnAssistantsToolsReadAsWhatIsWithheld() {
        XCTAssertNil(AccessPresentation.toolsText(GarageAccessTestResult(callerKind: "app")))
        let every = GarageAccessTestResult(callerKind: "mcp", tools: ["rag_search", "rag_agent"])
        XCTAssertEqual(AccessPresentation.toolsText(every), "Every MCP tool")
        let some = GarageAccessTestResult(callerKind: "mcp", tools: ["rag_search"], withheldTools: ["rag_ask", "rag_agent"])
        XCTAssertEqual(AccessPresentation.toolsText(some), "Withholds rag_ask, rag_agent")
        let none = GarageAccessTestResult(callerKind: "mcp", withheldTools: ["rag_search"])
        XCTAssertEqual(AccessPresentation.toolsText(none), "None; every tool is withheld")
    }
}

final class ScopeTestPresentationTests: XCTestCase {

    func testTheTemplateIsAScopePolicy() {
        XCTAssertTrue(ScopeTestPresentation.template.hasPrefix("package garage.ingest\n"))
        XCTAssertTrue(ScopeTestPresentation.template.contains("exclude contains"))
        XCTAssertTrue(ScopeTestPresentation.template.contains("include contains"))
    }

    func testTheVerdictSaysWhetherAndWhyNot() {
        XCTAssertEqual(ScopeTestPresentation.verdict(GarageScopeTestResult(included: true)), "Indexed")
        XCTAssertEqual(ScopeTestPresentation.verdict(GarageScopeTestResult(included: false)), "Not indexed")
        XCTAssertEqual(
            ScopeTestPresentation.verdict(GarageScopeTestResult(included: false, never: "it is empty")),
            "Never indexed: it is empty"
        )
    }

    func testEachStepNamesTheRuleThatDecided() {
        XCTAssertEqual(
            ScopeTestPresentation.reason(GarageScopeStep(path: "a/secrets", stage: "directory", included: false, by: ["no-secrets"])),
            "excluded by no-secrets"
        )
        XCTAssertEqual(
            ScopeTestPresentation.reason(GarageScopeStep(path: "build", stage: "directory", included: true, by: ["build-notes"], defaultReason: "excluded_dir")),
            "included by build-notes"
        )
        XCTAssertEqual(
            ScopeTestPresentation.reason(GarageScopeStep(path: "node_modules", stage: "directory", included: false, defaultReason: "excluded_dir")),
            "the walker leaves it out (an excluded folder name)"
        )
        XCTAssertEqual(ScopeTestPresentation.reason(GarageScopeStep(path: "a.md", stage: "file", included: true)), "the walker takes it")
    }

    func testDecidedByNamesTheScopePolicies() {
        XCTAssertTrue(ScopeTestPresentation.decidedBy(GarageScopeTestResult()).contains("walker"))
        XCTAssertEqual(ScopeTestPresentation.decidedBy(GarageScopeTestResult(policies: ["scope", "more"])), "scope, more")
    }
}
