<div align="center">
	<h1>jpak</h1>
	<picture>
		<img src="./resources/demo/demo.png" alt="jpak demo">
	</picture>
	<h3>A simple dependency and project manager for Java (or any other language!).</h3>
</div>

> [!NOTE]
> jpak is in development. Check out the change log [here.](./CHANGELOG.md)

## Quick Start
1. Download the latest release for your operating system [here.](https://github.com/brandonfglx/jpak/releases/latest)
2. Extract the `jpak` binary from the downloaded archive file
3. Optional: place your `jpak` with your other executables and add it to your `PATH`
4. Initialize a `jpak` project: `jpak init [PATH]`

Hooray! Now you have your very first `jpak` project. Most of the project configurations are stored inside the `project.toml` file, including information about your project: name, release version, etc. A [`git`](https://git-scm.com/) repository is **NOT** initialized for you, however a `.gitignore` file is included. Use the features below to customize your project.

## Features
 - init: initializes a `jpak` project
 - add: add a dependency from the dependency source (configurable in `project.toml`)
 - rm: remove a dependency
 - run: runs the project at the start point/file specified in `project.toml`
 - test: runs the project's tests located in the test folder specified in `project.toml`
 - lint: lints the current project based on an external linter or rules set forth in the file denoted in `project.toml`

# `jpak` Project Structure
```
 - src
 	- [directories, files, etc. for code]
 - build
	- [directories, files, etc. for build]
 - project.toml (stores project information)
```

# Technicals
 - TBD

# License
`jpak` is licensed under [GNU General Public License Version 3](./LICENSE)