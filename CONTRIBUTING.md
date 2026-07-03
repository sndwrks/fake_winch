# Contributing

We welcome all contributions! Thank you for taking the time to contribute to this project.

## Commit Naming

Please name your commits something that will be useful in future years. Also, it's helpful if you make changes in disparate places to make separate commits. For example, UI changes to add a motion pattern, and backend changes to add a motion pattern.

## Branch Naming Convention

Please name your branches using the following format:

```
main.<new-branch>
```

**Examples:**
- `main.fix-typo`
- `main.add-feature`
- `main.update-docs`
- `main.bug-123`

## UI Components

UI components live in the vendored design-system kit at `src/ui/` (CSS modules + design tokens + the unified `radix-ui` package). Extend that kit rather than adding new component libraries. All theming flows from `src/ui/styles/tokens.css`.

## Scope

DMX output and OSC output are permanently out of scope for this tool. Please don't open PRs adding them.

## Before You Open a PR

Run what CI runs:

```bash
npm test              # Rust unit tests in src-tauri
npm run typecheck     # TypeScript
npm run build         # frontend build
```

## Pull Request Process

1. Ensure your code follows the project's style and conventions
2. Update documentation as needed
3. Make sure all tests pass
4. Submit your pull request with a clear description of the changes
5. Please provide a simple list to validate the changes that you've made

## Questions?

If you have any questions or need help, feel free to open an issue or reach out to the maintainers.

Thank you for contributing!
