Inter 4.001, SIL Open Font License 1.1 (OFL.txt).
Copyright 2016 The Inter Project Authors, https://github.com/rsms/inter

The same Inter t3code's interface uses (it ships the variable build, @fontsource-variable/inter).
The font files are unmodified.

InterVariable.ttf and InterVariable-Italic.ttf are the variable builds (Inter 4.001,
"git-9221beed3"), copied unmodified from the cosmic-text crate's fonts folder (0.19.0, a
dependency already in Cargo.lock). The native UI's text is drawn with them, every weight and the
italics; Windows names the family "Inter Variable Text" (CP12.7).

Inter-Bold.ttf is the static Bold, from t3code's client bundle. It is not one of the app's text
fonts: the taskbar badge draws its figures from its outlines.
