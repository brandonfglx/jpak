# Release v0.0.2
What's new:
 - IDE support for jpak by borrowing `.project`/`.classpath` design of Eclipse projects (stores dependencies as `.jar`s inside `lib/`)

Caveats:
 - `test`, `pak`, and `lint` are not implemented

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
 - `test`, `lint`, and `pak` currently do not function