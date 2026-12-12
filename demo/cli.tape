# Terminal demo for the README. Regenerate with:
#   ./build.sh && vhs demo/cli.tape
Output docs/cli.gif

Set Shell "bash"
Set FontSize 18
Set Width 1320
Set Height 560
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "export PATH=$PWD/target/release:$PATH PS1='$ ' && clear"
Enter
Show

Type "md --version"
Sleep 400ms
Enter
Sleep 1s

Type "md --help"
Sleep 400ms
Enter
Sleep 3.5s

Type "md docs   # not a file"
Sleep 400ms
Enter
Sleep 2s

Type "clear && ./build.sh --help"
Sleep 400ms
Enter
Sleep 3.5s
