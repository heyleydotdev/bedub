# Bedub

Desktop app for producing TTS (text-to-speech) audio from written material, using AI voice models. This glossary covers the dubbing project domain.

## Language

**Project**:
The user-facing unit of work in Bedub: one piece of material being dubbed, with its own settings and output. Has a display name that need not be unique.
_Avoid_: File, document, session, workspace

**Project Browser**:
The app's entry screen: create a project, search and sort existing projects, open one.
_Avoid_: Home screen, start screen, dashboard, launcher

**Project name**:
The human-readable label shown in the Project Browser. Freely editable and not an identifier; two projects may share one.
_Avoid_: Title, filename

**Project location**:
The folder the user chose to hold a Project's files. Projects from every location are listed together in the Project Browser.
_Avoid_: Path, directory, save location

**Close Project**:
Saving the Script, ending work on the open Project and returning to the Project Browser.
_Avoid_: Back, close file, close window

**Exit**:
Quitting the app, as distinct from closing a Project.
_Avoid_: Quit project, close

**Script**:
A Project's material to be dubbed, as an ordered list of lines. Written in the Editor and saved into the Project.
_Avoid_: Text, document, transcript

**Script line**:
One unit of speech in a Script; later, the thing a voice and a piece of audio belong to. Positional: a line has no identity of its own.
_Avoid_: Paragraph, row, entry

**Editor**:
The screen where a Project's Script is written, one Script line per line of text.
_Avoid_: Text view, writer, transcript view
