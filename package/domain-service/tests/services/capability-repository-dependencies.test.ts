import { join, relative } from 'node:path'
import { describe, expect, test } from 'bun:test'
import ts from 'typescript'

const ROOT = join(import.meta.dir, '../..')

/** Where the full bundle legitimately arrives: registries and engine hooks that hand it to code declaring its own keys. */
const SEAMS: Record<string, string> = {
  'src/capabilities/notifications/notification-trigger-registry.ts': 'trigger context; each trigger declares its keys with repositoriesOf',
  'src/capabilities/notifications/delivery/workflow-notification-runner.ts': 'handler context; each handler declares its keys with repositoriesOf',
  'src/capabilities/academics/marks-batch-context.ts': 'prepareBatch decorates the entity engine\'s bundle with cached reads',
}

function isGuarded(fileName: string): boolean {
  const path = relative(ROOT, fileName)
  if (SEAMS[path])
    return false
  return (path.startsWith('src/capabilities/') && !path.startsWith('src/capabilities/imports/') && path !== 'src/capabilities/shared/repositories.ts')
    || path.startsWith('src/services/entities/config/')
    || path === 'src/services/entities/entity-config/tenant.ts'
}

function findViolations(): string[] {
  const config = ts.parseJsonConfigFileContent(ts.readConfigFile(join(ROOT, 'tsconfig.json'), ts.sys.readFile).config, ts.sys, ROOT)
  const program = ts.createProgram(config.fileNames.filter(name => name.includes('/src/')), config.options)
  const checker = program.getTypeChecker()
  const port = program.getSourceFile(join(ROOT, 'src/ports/school-repositories.ts'))!
  const declaration = port.statements.find(s => ts.isInterfaceDeclaration(s) && s.name.text === 'SchoolRepositories') as ts.InterfaceDeclaration
  const bundle = checker.getDeclaredTypeOfSymbol(checker.getSymbolAtLocation(declaration.name)!)
  const isBundle = (node: ts.Node) => checker.getTypeAtLocation(node) === bundle

  // Entity config factories receive the bundle from the engine and name their own repositories from it.
  const fromConfigFactory = (node: ts.Node) => {
    const declaration = ts.isIdentifier(node) ? checker.getSymbolAtLocation(node)?.valueDeclaration : undefined
    const holder = declaration && ts.isBindingElement(declaration) ? declaration.parent.parent : undefined
    const source = holder && (ts.isParameter(holder) ? holder : ts.isVariableDeclaration(holder) ? holder.initializer : undefined)
    return !!source && checker.typeToString(checker.getTypeAtLocation(source)) === 'EntityConfigFactoryInput'
  }
  // Callback types describe what the engine hands over, not what a function asks for.
  const inTypePosition = (node: ts.Node) => ts.isFunctionTypeNode(node.parent) || ts.isMethodSignature(node.parent) || ts.isCallSignatureDeclaration(node.parent) || ts.isConstructorTypeNode(node.parent)

  const violations: string[] = []
  for (const file of program.getSourceFiles().filter(f => isGuarded(f.fileName))) {
    const report = (node: ts.Node, rule: string) =>
      violations.push(`${relative(ROOT, file.fileName)}:${file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1} ${rule}: ${node.getText(file).slice(0, 80)}`)
    const visit = (node: ts.Node) => {
      // A repository read straight off the full bundle, without declaring it.
      if ((ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node)) && isBundle(node.expression) && !fromConfigFactory(node.expression)) {
        report(node, 'reads the full repository bundle')
      }
      // The bundle handed on whole; only the workflow scope picker may take it.
      else if (ts.isPropertyAccessExpression(node) && node.name.text === 'repositories' && isBundle(node)
        && !(ts.isCallExpression(node.parent) && node.parent.expression.getText(file) === 'pickWorkflowRepositories')
        && !(ts.isPropertyAccessExpression(node.parent) || ts.isElementAccessExpression(node.parent))) {
        report(node, 'passes the full repository bundle on')
      }
      // A signature or field that asks for the full bundle.
      if ((ts.isParameter(node) || ts.isPropertySignature(node) || ts.isPropertyDeclaration(node) || ts.isVariableDeclaration(node)) && node.type && !inTypePosition(node) && checker.getTypeFromTypeNode(node.type) === bundle)
        report(node, 'declares the full repository bundle')
      ts.forEachChild(node, visit)
    }
    visit(file)
  }
  return violations
}

describe('capability repository dependencies', () => {
  test('capabilities and entity configs declare the repositories they read', () => {
    // Narrow with repositoriesOf / accessRepositoriesOf, a Pick<SchoolRepositories, …> parameter, or a workflow scope.
    expect(findViolations()).toEqual([])
  }, 60_000)
})
