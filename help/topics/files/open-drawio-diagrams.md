---
id: open-drawio-diagrams
title: Open a .drawio diagram
summary: Open a .drawio or .dio diagram as a new drawing, see what was left out, and save it as a RDrawCraft drawing.
keywords: drawio, dio, open, import, diagram, convert, file
site: no
---
RDrawCraft opens a diagram saved as `.drawio` or `.dio` as a new drawing. It reads the file and never writes it.

## Open a diagram

1. Open the File view and choose [Open](cmd:file.open).
2. Choose a file that ends in `.drawio` or `.dio`. The list of file types has an entry for them. A diagram that has another name, such as `.xml`, opens from All files: RDrawCraft reads what is in the file, not its name.

In the desktop app you can also drop the file onto the drawing window. If the open drawing has changes, RDrawCraft asks whether to save them first: Cancel keeps the drawing and its changes, and Don't Save opens the dropped file, leaving the drawing on disk as it was.

If there is too little memory to calculate the diagram or route its connectors, RDrawCraft tells you and keeps your current drawing open.

The drawing takes the file's name. It has no file of its own yet, so it shows no unsaved mark until you change it.

## What opens

- Every page, with its layers.
- Shapes with their fill, line, shadow, locks and groups.
- Connectors, glued to their shapes, with their line ends and labels. RDrawCraft routes a right-angle connector that has no bends of its own.
- The text of shapes and connectors, and their data, links and tooltips.

## What is not read yet

Pictures, page colours, the shapes of stencil libraries and diagrams stored inside pictures are not available yet. A shape from a library opens as a rectangle that keeps its name.

## Read the card

A card over the new drawing says what was left out, drawn plainly or routed again, with counts. Close it with its button. It goes when you make or open another drawing.

## Save the drawing

Choose [Save](cmd:file.save). RDrawCraft asks for a name and offers a `.rdrawcraft` file first, in the folder the diagram came from. The same drawing can be saved as a VSDX or an OpenDocument file with [Save As](cmd:file.save_as). The diagram you opened stays as it was.

## From the command line

The command line converts a diagram without the window:

```sh
rdrawcraft-cli convert flow.drawio --out flow.rdrawcraft
```
