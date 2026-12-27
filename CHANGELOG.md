# Release v0.1.4
 - Add option to pass in additional arguments to underlying commands (build, pak, run, test)

# Release v0.1.3
 - Revert v0.1.1 change - make CI more strict (do not permit failed macos-latest runner)
 - Enhance `update` - update all dependencies & jpak using `jpak update`, update certain dependencies: `jpak update [groupId]:[artifactId]:[version?]`, and change what gets updated using `--no-self` or `--no-deps`

# Release v0.1.2
What's new:
 - Fix `native-image` not being found when using Oracle's GraalVM build for GitHub Runners

# Release v0.1.1
What's new:
 - Relax CI build restriction to allow for failed builds

# Release v0.1.0
What's new:
 - `project.toml` overhaul: SDKs are now determined at runtime instead of being statically linked inside project.toml (if version is compliant)
 - Added `switch`: opinionated command to switch attributes (depends on the project's language)
 - GraalVM support: added GraalVM support under a new packaging option (native-image) under `pak`
 - Remove duplication of tooling (backend improvements)
 - CLI is now more explicit when inputting invalid inputs
 - Downloading dependencies are now parallelized
 - `jpak` now considers incremental builds by comparing SHA-256 hashes and fingerprints
 - CLI now has more options (such as --verbose, --quiet, etc.) for most commands
 - Updated CI to run checks
 - General performance improvements

# Release v0.0.4
What's new:
 - update: jpak can now update itself when `jpak update` is called. It first compares the current version with the latest release on GitHub and asks the user whether it should continue the update (if it exists). Then, `jpak` will replace itself and complete the update process.

# Release v0.0.3
What's new:
 - pak (actually implemented this time): packages the code into a binary or OS-specific package format - using jpackage
 - test: specialized test directory to run tests with - relies on the language to have a testing framework (`jpak` does not provide a testing framework, only the harness that runs the testing code seperately from building)
 - Minor performance improvements

Caveats:
 - Currently, there is no way to generate a "fat" JAR with all bundled dependencies since that would require unpacking all dependency JARs, transfering files, modifying manifests, and a lot of work compared to just using the OS installers where everything is already present

# Release v0.0.2
What's new:
 - IDE support for jpak by borrowing `.project`/`.classpath` design of Eclipse projects (stores dependencies as `.jar`s inside `lib/`)

Caveats:
 - `test` and `pak` do not function

# Release v0.0.1
What's new:
 - init: initialize a jpak directory, set language using `--language` or `-l`
 - add: add a dependency using the Maven Central Repository (when using `--lang java`)
 - rm: remove a dependency
 - build: build the project - uses javac to compile (dependencies don't work)
 - run: builds and then runs the project - uses java to run (dependencies don't work)
 - pak: packages the code into a binary or OS-specific package format - using jpackage (configs not set, so running it wouldn't work)

Caveats:
 - Java is the main language being developed, eventually there will be methods to add your own language with official support for other languages coming sometime in the future that needs to be implemented by the user
 - `test` and `pak` currently do not function