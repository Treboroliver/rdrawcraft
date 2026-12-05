# rdrawcraft-mxfile

The reader of draw.io files for RDrawCraft, named for the `mxfile` root element of those files (the design of the import and its plan are the project's; the contract is the draw.io specifications under `/`).
It is a layer-3 crate, a file format beside `odg`, `vsdx` and `native`: it finds a drawing in a file, decodes its pages and reads them into the ShapeSheet model within budgets.
It is import only, and **so far its pages, cells, style strings, labels, the model of shapes, connectors, text and data are built**: the sniff,
the compressed page, the walk of a file to its pages, for each page its settings, its `defs` and its cells, repaired into a tree with their places on the page, the reader of a cell's style
string, the reader of labels, and the model: the pages, layers, shapes, outlines, fill, groups, connectors, text and data of the drawing. What the tasks that follow make (pictures and inline
stencils: PICTURES and STENCIL) is counted in a temporary class and not dropped without a word, and the engine opens these files as new
drawings (`rdrawcraft_engine::drawiofile`: it works every page out, routes the connectors in `Report::to_route` and words `Report::warnings` for the person).

## What it reads

`read(&[u8], &Limits) -> Result<Read, DrawioError>` takes the bytes of a file and gives a `Read { doc, report }`: a new `Document` with a page for each page of the file (the shapes of each in it), and a
`Report` with the form of the file, the warnings by class (a count and up to 200 named cases each), the connectors to route and the work the read did.
`file::read_sources` is the same walk that hands each page on with what it holds (`PageSource`: its place, id and name, its settings, its `defs` and its `Graph` of cells) and gives the file's own properties.

* **By its bytes, never by its name** (`sniff`). A PNG signature is an image that may hold a drawing; otherwise the bytes are text
  (UTF-8 with or without a byte order mark, UTF-16, US-ASCII) and the name of the root decides: `mxfile` is a file of pages, `mxGraphModel` and `diagram` are one page with no
  wrapper, `svg` is an image that may hold a drawing, `mxlibrary` is a library of shapes. The sniff looks at no more than 64 KiB (a mark, a declaration, comments, a DOCTYPE, white
  space) before the root's name, and claims nothing else, so a VSDX, an `.odg` or a `.rdrawcraft` file (ZIP archives) is never read as a drawing.
* **The pages**. An `mxfile` is walked **one `diagram` at a time** through the container's stream of the root's children, so that what is held is one page's tree and
  not the file's. A page is named by its `name`, or `Page-N` for its place; a name is cut to 255 characters, has its control characters made spaces and is made unique
  (`A`, `A (2)`, `A (3)`). A page with no id takes its place (from 0) as its id, and one that repeats an earlier id is counted. Children of `mxfile` that are not pages are counted and
  skipped; a file with no page is one empty page.
* **The compressed page** (in `decode`). The page's text is Base64 of raw DEFLATE of the URI-encoded XML, and the reader reverses the steps: the forgiving Base64 of
  browsers (white space anywhere, missing padding), the container's bounded inflate, `decodeURIComponent`, the clean of the characters XML cannot hold, and the parse. XML that was
  never URI-encoded and a zlib stream are read and say so. A page that fails a step is **empty, with a warning that names the page and the step**
  (`drawio_page_undecodable`), and the other pages are read. Each step is public on its own, so that the vectors of the specification hold each to its text.
* **A file that is one page** (a bare `mxGraphModel`, or a `diagram`) is a page named `Page-1` or by its name.
* **The file's own properties** (`file`). The `vars` of the `mxfile` are read from their JSON by a reader of the crate's own (one pass, an explicit stack for nesting, 64 levels at the
  most): text, numbers as written and flags, a name written twice with its last value at its first place, at most 320,000 names kept **as they are read**, so that a member past the cap is
  checked and skipped and never held. No other attribute of the `mxfile` changes the drawing.
* **A page's model** (`file`). Its settings, held to the ranges that keep a page's size a number: `pageWidth` and `pageHeight` (850 by 1,100 when missing or no number, held to 1 to
  1,000,000 px), `pageScale` (1, held to 0.001 to 1,000), `background`, `math`, `shadow`, and the `src` of `backgroundImage` (the last member of that name, read from the JSON as `vars`
  is, and nothing else of it kept). The `data` of each `def` of the `defs`, by position, never expanded here. The editor's own settings are skipped.
* **A page's cells** (`cells` and `geom`). The flat list of the `root` becomes a `Graph`:
  * **Wrappers**: any element that is not an `mxCell` is the cell's user object (`label`, `tooltip`, `link`, `linkTarget`, `tags`, `placeholders`, and every other attribute as a
    property in the order written), its first `mxCell` carrying the rest; the wrapper's id and label win over the cell's.
  * **Ids**: the first cell with an id owns it, and every later cell with it is kept under an id of the reader's own (`<id>~2`, `<id>~3`, probing past the ids the file has), while every
    `parent`, `source` and `target` that names the id means the first.
  * **Parents** (and the design's amendment of R24): **one linear walk**, each cell visited once by an explicit stack. The root is the cell `0`, else the first that is neither vertex nor
    edge, else the first. A cell with no parent, a parent that is not in the page, a parent that is itself or a cycle of parents, or a chain deeper than 200 levels is moved to the end of the first
    layer in the order of the file, and counted (`drawio_parent_missing`, `drawio_parent_cycle`, `drawio_too_deep_tree`); with no layer it is left out (`drawio_cell_dropped`).
  * **Roles**: the root, a layer (a child of the root, whatever its flags say), a shape, a connector (a cell with both flags too), a connector's label (a relative shape in a connector), a port (a
    relative shape in a shape), and a cell that is neither vertex nor edge, whose children are walked as a group's.
  * **Places**: a cell's box on the page is the sum of its own and its ancestors' (an absolute geometry from its parent's origin, a port from the share of its parent's size plus its offset),
    held within 10,000,000 px at each step. A connector has no box (its waypoints are measured from its parent's origin), and nor has a label (its place needs the connector's path).
  * **Numbers**: every number is a finite decimal number within the cap, or 0; a size below 0 is 0; at most 10,000 waypoints a connector. Each repair is counted, once a page, with how many.
  * **Skipped, and counted**: an attribute that the table does not list (once a page, with the first names), and an element that is not read (by its name).
* **The model** (`model`, below).
* **Labels** (`html`, S-R24 to S-R27). `read_html` reads a label whose cell has `html=1`, and `read_plain` one that has not, into a `Label`: its
  paragraphs, each with the alignment its block says and its runs (text, and a `RunFmt` that says only what the label's markup says: bold, italic, underline, strike, sub or
  super, a family, a size in px, a colour), and the first link it holds when it is `http:`, `https:`, `mailto:` or a page link. **RDrawCraft never renders HTML**: the tokenizer is the
  crate's own (adapted from WordCraft's, `docs/provenance.md`), and what the table of S-R25 does not name keeps only its text. `b` `i` `u` `s` `sub` `sup` `font` `span` `a` give
  a format; `div` `p` `h1` to `h6` `li` `tr` `blockquote` `pre` end the paragraph; `br` is a line break (U+2028) in it; a list item starts with "• " or "1. "; a table row is a
  paragraph with a tab between its cells; `style` is read for `font-family`, `font-size`, `color`, `font-weight`, `font-style`, `text-decoration` and `text-align`. `script`,
  `style` and `template` go with what is inside; `img`, `svg`, `math`, `iframe`, `object`, `form` and the rest that cannot be shown go with it too and are counted
  (`drawio_label_content_dropped`); any other element is its text. The six named references of S-R25 and numeric references are characters, any other name is left as it is, and a
  character XML cannot hold is taken out. White space collapses as HTML collapses it, and a `br` at the end of a block makes no line. In a plain label a line feed is a line break and
  nothing else is read; with the drawing's `math` on, a label with text between `$$` and `$$` is shown as it is and counted (`drawio_math_shown_as_text`).

## Style strings (`style`, S-R1 to S-R9 and S-R17 to S-R23)

A cell's look is one `style` attribute. `StyleCache::resolve(text, kind, &mut Reading)` gives a typed `Style`, and each distinct text of each kind is parsed once and shared.

* **One pass, no trimming** (S-R1). The string is split at every `;`; a piece with `=` is a key and a value (the value is everything after the first `=`), a piece without one names a style of
  the stylesheet (a name it does not have is ignored), an empty piece is nothing. Case counts. A text value is a place in the style's own text, never a copy.
* **Defaults and named styles** (S-R2, S-R7, S-R8). A shape and a connector start from the stylesheet's defaults, unless the string starts with `;`; the pieces then apply left to right, a named
  style's keys copied in where it stands, and a value of `none` takes its key away (S-R4). The list of named styles, with the nine colours and their plain twins, is `named.rs`.
* **Typed by the key** (S-R5, S-R9, S-R17). A number is a finite decimal within the read's coordinate range (`0x2`, `Infinity`, `1e999` are not), a flag is on for a number but 0 and for `true`,
  a colour is `#rgb` to `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()`, `hsla()`, a CSS name, `light-dark()` (its first colour) or one of six keywords, and a word is one of its key's. A value that is not
  what its key reads is dropped, so that the built-in value of S-R9 applies (a colour: `default`), and **one `drawio_style_bad_value` names the key**; an empty value is no value; nothing fails a cell.
  A colour of more than 256 bytes is no colour before it is looked at. **The built-in family** is `Arial,Helvetica` (`Style::font_family`): a style that names none, one that
  starts with `;` and a key that `none` or an empty value took away have it, and the default style's `Helvetica` is what a style that does not start with `;` has.
* **Colours against the parent** (S-R17). `Style::paints(parent)` resolves `default` (the light-mode colour of its key), `inherit`, `parentFillColor` and `parentStrokeColor` against the parent's
  colours (a layer's children get `default`), and `fillColor` and `strokeColor` against the cell's own: one level, never a loop.
* **Keys it does not read** (S-R6, S-R38). They change nothing, and `StyleCache::finish` puts the twenty most frequent in `drawio_style_keys_ignored`, counted once for each cell that has them. The four effect keys (`glass`, `sketch`, `comic`, `rough`) are read as flags and are no ignored keys: the model counts each cell that turns one on in `drawio_effect_dropped`.
* **Budgets.** The bytes of a text are charged when the cache hashes it and again when the grammar walks it; each piece and each key a named style adds are charged before they are applied
  (`ReadWork::style_bytes`, `style_pieces`). A megabyte of `;`, two hundred thousand named styles, a million keys and a colour of a million `light-dark(` each cost what they are.

## The model (`model`; M-UNIT, M-PAGE, M-LAYER, M-SHAPE, M-GEO, M-FILL, M-GROUP and M-PROTECT)

The drawing starts as `Document::empty()` with the root style of a new drawing, which every shape is linked to, as the shapes of the other readers are. Each page's cells are made shapes by **two
passes that visit each cell once and charge it** (`ReadWork::model_cells`): the first, parents first and in drawing order, gives each its id, its style and colours, its box and the extent of the
drawing; the second, children first, makes each vertex a `Shape` that holds its members.

* **Units**: one px is 0.01 inch, in every length; the model's y grows up, so a page point is `(0.01 * (x - OX), PH - 0.01 * (y - OY))` inches, **at the origin of the page's grid**. A
  `rotation` is an `Angle` of the other sign, in degrees shown, written only when it is not 0.
* **Pages**. A page's name is made unique and cut as before, **compared without regard to case** (two pages named `Plan` and `PLAN` are given two names, as the engine's own pages are held). **The page is the grid of draw.io's page tiles that holds the drawing** (`pages::tiles`): tiles of `pageWidth` by
  `pageHeight` times `pageScale` px from the one that holds (0, 0), as many as cover the extent of every shape's box **turned** by its rotation, the waypoints and free ends of connectors
  and a container's expanded box, so that a shape at a negative coordinate is on the page; a page with nothing in it is one tile. `PageWidth` and `PageHeight` are the grid in inches,
  and a `pageScale` other than 1 gives `PageScale` 1 and `DrawingScale` `pageScale`. The page's colour and background page are '.
* **Layers**. One layer is no `Layer` row; two or more give a row each, in order, `Name` the layer's value (or `Layer N`), trimmed, made unique, and **the five names an OpenDocument
  drawing reserves taken** (a layer of one would be lost in that format), `Visible` and `Print` 0 for `visible="0"`, `Lock` 1 for `locked=1`; every shape, a group's members too, has
  `LayerMember`. The shapes are written layer by layer.
* **Shapes**. Each vertex is a `Shape`, or a `Group` when it has members or connectors, with `ID` from 1 in drawing order across the page and its groups (**a connector and
  a label take theirs too, so that the ids of the shapes do not move when connectors are made**), no name, `Width` and `Height`, `LocPinX` and `LocPinY` as `Width*0.5` and `Height*0.5`, `PinX` and
  `PinY`, `FlipX` and `FlipY` (a group has neither: its outline is mirrored), and style links to the root. A cell that is neither vertex nor edge draws nothing and hands its children to its
  parent. A hidden cell is kept hidden (`NoShow` on its sections, `HideText`), but not the children of a collapsed container.
* **Outlines**. The table of as `Geometry` sections whose rows are formulas of `Width` and `Height` (`MoveTo`, `LineTo`, `EllipticalArcTo`, `Ellipse`; shares
  of the box, rounded to nine places, a bare `Width` or `Height` for 1 and the constant 0 for 0): box, ellipse, double ellipse, rhombus, triangle, hexagon, parallelogram, trapezoid, step,
  process, note, card, the four cylinders, document (two quadratic curves of 16 rows each), line, partial rectangle, waypoint, and the swimlane (header and body). `size` is a share, or px
  with `fixedSize=1`, held to what keeps the outline in its box; `direction` turns the points after the shape is built in a box of swapped sides for a quarter turn; `rounded` gives
  `Rounding` (a share of the shorter side as `MIN(Width,Height)*0.15`, or a length). Every other name, `mxgraph.*` included, is **the box as a stand-in**, counted by name
  (`drawio_shape_approximated`, the 20 most frequent) and kept in a `User` row `drawio_shape` (and `drawio_icon` for the icon it names).
* **Fill, line, shadow**. `FillPattern`, `FillForegnd` and `FillForegndTrans`, a linear gradient (`FillGradientEnabled`, `FillGradientAngle` by the direction, two `FillGradient`
  rows), `LinePattern` (the dash codes), `LineColor`, `LineWeight`, `LineColorTrans`, and a shadow of 2 px by 3 at a quarter of the black. **A colour's own opacity is part of the
  transparency**, which does not say. `glass`, `sketch`, `comic` and `rough` are counted once for each a cell turns on and the shape is drawn plain (`drawio_effect_dropped`).
* **Groups**. **A member is measured in its group's frame**, and in a turned group it is put where it was before the turn (its centre's offset from the group's, turned back
  by the group's rotation; its own `Angle` less the group's), so the model's group transform reaches it where the file saved it. A collapsed container opens expanded in its alternate box
  (`drawio_container_expanded`), its children moved with it.
* **Protection** (M-PROTECT). `movable`, `resizable`, `rotatable`, `deletable`, `editable` and `locked` give the `Lock...` cells that are on.
* **What a later task makes** is a stub in `model/mod.rs` that counts what it leaves out in the temporary class **`drawio_not_read_yet`**, by construct (`images`,
  `stencil`): pictures and the page's colour, inline stencils (a stencil's shape is the box meanwhile); the text and data stubs were filled by and their counts are gone. The task that
  fills a stub removes its count, and checks that the class is gone.
* **Budgets.** Each cell visited, each name tried for a page or a layer, each waypoint taken into the page's extent and each cell, row and section written is charged to the read's work before the
  next (`model_cells`, `name_tries`, `model_items`). Each shape is charged to **the model's budget of memory** (`Limits::max_model_bytes`, 1 GiB; `cost.rs`) by what its sheet holds, counted by the
  sizes of the model's types, **after it is made and before the next is begun**, so that a page of a million cells is refused (`out_of_memory`) after a few and never built whole;
  `Report::model_bytes` is what was kept. Formulas are parsed once and shared. A name of a page or a layer is made unique with a counter for each prefix that forms a candidate, so that
  every candidate is tried once and names that differ only past the cut cost a try each.

## Connectors (`model/edges`)

The connectors of a page are made **before its shapes** (`Builder::make_edges`), each as a one-dimensional shape that the engine edits like one it made itself: the frame cells, the glue formulas and
the `User` row `RDrawCraftRoute` of `connector.add` (a test compares them with its own), `ObjType` 2 and `GlueType` 2, **`FillPattern` 0** (No Fill, as every connector RDrawCraft makes has, the owner's ruling of 2026-11-26: a file gives a connector no fill), and `Connect` rows for the page, the begin's before the end's in the order of the connectors.

* **The ends** (`ends`, `perimeter`). A **floating** end (no `exitX` and `exitY`) lies where the line from its shape's centre toward the next point of the route (the first waypoint for
  the source, the last for the target, else the other end) crosses the shape's outline (the box, an ellipse, or the polygon M-GEO builds, its arcs flattened to sixteen steps; carried through the shape's
  turn and mirror), and is glued to **the whole shape** (`ToPart` 3, plain values). A **fixed** end lies at its box point plus `exitDx` and `exitDy`, moved to the outline along the ray from the centre
  unless `exitPerimeter=0`, and is glued by **point glue**, the formula `PAR(PNT(Sheet.<id>!Connections.X<n>,Sheet.<id>!Connections.Y<n>))` in both cells, to the connection row at that place within
  0.5 px, or to a **row the reader adds** with the outward direction of the side it is nearest. A floating end on a shape with a `portConstraint` (or the connector's `sourcePortConstraint` or
  `targetPortConstraint`: the words `north`, `south`, `east` and `west` are looked for anywhere) is glued by point glue to the nearest side the words allow. An end that names no shape, or a cell
  that is none, is free at its `sourcePoint` or `targetPoint`, else at the first or last waypoint, else at the other end, and is counted (`drawio_end_unresolved`).
* **Connection rows** (`points`). A shape has the four standard rows of the `.odg` reader (top, left, bottom, right, with their directions), or one row for each point of `points=[[x,y,...]]`
  in order (`Width*<x>` plus the offset in px), or none (`points=[]`, `connectable=0`). The rows the reader adds are found by **a grid of the shape's rows built once** and asked in constant work.
* **The route** (`route`), approximate since draw.io's routers are not documented: no `edgeStyle` is straight through the waypoints; a right-angle style goes through each waypoint by a
  level leg and an upright one (the first leg leaves a fixed source by its side, the last arrives at a fixed target by its side, the others turn after the leg before; `ConFixedCode` 3 when there are
  waypoints), and with none it is a provisional route that the engine replaces: the connector is **listed in `Report::to_route`** with `ConFixedCode` 0 and the place of its own label; `curved=1` is a
  quadratic spline over the same points; `loopEdgeStyle` and a connector whose ends are one shape (with no waypoint) are a loop 20 px out of the right side. `rounded` (on by default) gives `Rounding`.
* **Line ends** (`arrows`): `startArrow` and `endArrow` as the model's numbered line ends by the table, filled or hollow, in the size class whose base is nearest
  `0.005 * (size + width) - 0.01 * width` inches; a mark the model draws as something near is counted (`drawio_arrow_approximated`), and `jumpStyle` is lost and counted (`drawio_jump_dropped`).
* **Labels** (`labels`): the connector's own label, or else its first label cell, is its text, its block centred at the label's anchor (a share along the route, to a whole px as draw.io has it,
  and a distance to the left of the way); **each other label cell is a text shape of its own, right after the connector, tied to the route by formula**
  (`PNTX(PAR(POINTALONGPATH(Sheet.<c>!Geometry1.Path,<t>,<d>)))`; a positive `d` is the left of the way, as `POINTALONGPATH`'s own is, which the evaluator confirms), at most 2,000 a page, the rest placed
  at their anchor as values and counted (`drawio_label_not_tied`). The route is measured once for all the labels of a connector, and a label finds its place by a binary search.
* **In a group**: a connector is a member of its parent's group, measured in the group's frame; a port is a member of its shape and a connector glues to it.

A relative connector child with an explicit shape such as `message` and positive width and height uses its offset to place the top-left corner of its box.
The text takes the box's centre and rotation. The page tiles cover the entire box. On a straight horizontal or vertical wire passing through its
waypoints, the child's position is measured between the terminal faces. A generated lead along the face of a floating rectangle or the outer edge of a swimlane is outside that span.

## Text and data (`model/text`, `model/data`)

After a shape's data, its label is written as its text (`model/text`). The label is read by [`html`](src/html/mod.rs) (plain, or HTML when the style says `html=1`; RDrawCraft never renders it) into paragraphs of runs.

* **The text** is the label's characters, a line feed between paragraphs (it ends a paragraph, and is in the run before it) and the soft break U+2028 inside them. **A run's format is a `Character` row**:
  row 0 is the look the cell's style gives (`Font` the first family, `Size` 0.01 inch to the px shown in `PT`, `Style` bold 1, italic 2 and underline 4, `Strikethru`, `Color`, and
  `ColorTrans` from `textOpacity` and `opacity`; a style with no family has `Arial,Helvetica`, a size is held to 1 to 500 px, and a text colour that is none is black), and each other format that a run
  has (bold, a `font` face, size or colour, `sub` and `sup`, a `style` attribute) is a row of its own, numbered in the order the formats first come and holding every cell, since a row of 1 or more
  inherits nothing. Runs of one format share a row. **A paragraph's alignment and direction are a `Paragraph` row** (`HorzAlign`, and `Flags` 1 for `textDirection=rtl`), row 0 the cell's own. The direction is the cell's, so every row of a label has it; `HorzAlign` is what the style or the paragraph says in either direction (a program that mirrors a right-to-left paragraph, as RDrawCraft does, draws left on the right: open, gap F56). A `cp` or a `pp` stands where the row changes; a text with
  one row of each kind has none, and one that has a marker has one before its first characters. **A row of `IX` 1 or more, of `Character` or of `Paragraph`, also states every cell the root states for its section** (`rdrawcraft_doc::root_text`), as the rows the engine and the `.odg`
  reader make hold every cell, so that a program that reads a saved file finds no cell missing. At most 65,536 rows of a kind are named: runs past them take the row before, counted in
  `drawio_label_format_dropped`.
* **The text block**: the margins (always written: the root style has 4 points), `VerticalAlign`, `TextBkgnd` for a shape's `labelBackgroundColor`, `HideText` for `noLabel`, and, for
  a shape's own box, the block's width and place: the box when the label wraps; the width of its text, `MAX(Width,TEXTWIDTH(TheText))`, when it does not (cached as the box's, which the engine's finish
  measures), pinned left or right of the box when the label is aligned so; a block of the box's size beside the shape for `verticalLabelPosition` and `labelPosition` (`Height*1.5`, `-Height*0.5`,
  `-Width*0.5`, `Width*1.5` for its centre); a quarter turn with its size swapped for `horizontal=0`; and a swimlane's header. A connector's own label and the text of a label cell keep the block
  `model/edges` placed.
* **Placeholders** (`placeholders`, `lookup`): in a label whose wrapper says `placeholders="1"`, `%%` is `%`, and `%name%` is looked for in the cell's own properties (a **field**: a `fld` and a row of
  `Field`, `Prop.<row>`), in each ancestor's up to the page's root cell, in the file's `vars` (**copies** of the text at import) and last among the names draw.io predefines: `%page%`,
  `%pagenumber%`, `%pagecount%` and `%filename%` are fields (`PAGENAME()`, `PAGENUMBER()`, `PAGECOUNT()`, `FILENAME()`), `%id%`, `%width%` and `%height%` are copies (a field's row holds the picture of its kind, `@` for a text and `esc(0)` for a number, never an empty one), and `%date%`, `%time%` and
  `%timestamp%` are left as written (a read has no clock: it gives the same drawing twice) and counted with the copies in `drawio_placeholder_frozen`, one for each label. A name found nowhere is
  left as written, and its closing `%` can open the next, so `50% of %owner%` replaces `%owner%`. At most 1,000 candidates a label are asked (the rest of the label is left as written), each name once
  a label, each through at most the 200 ancestors; the text a label comes to is held to 1 MiB (a longer value is cut where a character ends and counted in `drawio_label_too_long`), and a value is
  copied only as far as that room goes. A line feed in a copied value is the soft break; **in a field** the value is the property's own text, a line feed included, which is what the evaluator reads from the row, what
  the field caches and what the engine's refresh of a field shows (so a full evaluation changes no cached value and a refresh no text).
* **Text cells say `STR`** (`Sheet::fit_string_units`, applied to each shape's and page's sheet before it is charged to the model), as every text cell the engine writes does.
* **Data** (`data`): each property of a wrapper is a `Property` row (`Label` the name as written, `Value` the text with the unit `STR`, `Type` 0; the row's name is the property's with
  every character outside `A-Z a-z 0-9 _` made `_`, cut to 120 and made unique ignoring case by `_2`, `_3`; past 320,000 rows a section holds the rest are dropped and counted,
  `drawio_too_many_properties`); `tags` are the row `drawio_tags`; `link` is the row `Row_1` of `Hyperlink` (`Address` for `http`, `https` and `mailto`, with `NewWindow` for `_blank`; `SubAddress` the name of
  the page with the id a page link names; any other link is lost, `drawio_link_dropped`), else the first link of the label; `tooltip` is the shape's `Comment`, its placeholders copied. The page's own data
  (the root cell's wrapper) are `Property` rows of the page sheet but for `animation`, `styleRules` and `dataSources`, which are lost (`drawio_page_data_dropped`); the file's `vars` are the document's
  custom properties, strings, in the form the `.odg` reader's are.
* **What waits for the last page** (`fixups`): the pages are read one at a time, so a link to a page that comes later and the count of pages that `%pagecount%` shows are written with a stand-in and made
  right when the file is read, by one walk of each page that holds one, which finds each shape by a set and changes it once. A link to a page already read is written at once.
* **Work.** Each lookup is charged its name and a step for each cell it passes; the properties of a cell are found by the hash of their names, charged by the bytes hashed, once for the cell; the scan of a run
  is charged for its bytes; each property is charged as it is looked at, and the rows of a wrapper are checked against the model's memory **before the first is made**; each new row of `Character` is checked
  before it is made, and the parts of a text are charged to the memory in full.

## What it refuses

A refusal is a `DrawioError` with a kind, a class word of the specification and words that name no content beyond a page's name, cut and escaped:

| Class | When |
|---|---|
| `drawio_not_a_drawing` (`NotMine`) | any other root, a ZIP, an image with no drawing (SVG and PNG are claimed by the sniff and read), anything else: the engine goes on to the next reader |
| `drawio_library_not_drawing` | the root is `mxlibrary` |
| `drawio_encoding_unsupported` | a declared encoding other than UTF-8, UTF-16 and US-ASCII |
| `drawio_entity_refused` | a document type or an entity declaration, in the file or in a decoded page |
| `drawio_too_large`, `drawio_ratio_exceeded`, `drawio_too_deep`, `drawio_too_complex` | a cap below |
| `out_of_memory` | the model would hold more than the budget of memory a read is given (`Limits::max_model_bytes`), or memory ran out while a page was decoded |
| `xml_malformed` | XML that does not parse |

## The caps (`limits.rs`, every one a field of `Limits` too)

| What | Cap | Past it |
|---|---|---|
| The file | 256 MiB | `drawio_too_large`, before a byte is looked at |
| One page's XML, plain or inflated and decoded | 64 MiB | `drawio_too_large`, the byte past it the last one made |
| The XML of all the pages, decoded | 256 MiB | `drawio_too_large`: the sum is capped, and not only each page |
| An inflated page against its compressed size, past 1 MiB | 200 to 1 | `drawio_ratio_exceeded`, at the first chunk that shows it |
| XML depth, the root's level included | 64 | `drawio_too_deep` |
| Items of one page's XML tree | 6,000,000 | `drawio_too_complex` |
| Elements of one page's model | 2,000,000 | `drawio_too_complex`, counted before any cell is read |
| Cells of one page (every element of the `root`) | 1,000,000 | `drawio_too_complex`, counted before any cell is read |
| Levels of cells below a layer | 200 | the cell is moved to the first layer, `drawio_too_deep_tree` |
| One attribute value | 32 MiB | `drawio_too_large` |
| Pages | the model's 1,000 | `drawio_too_complex` |
| Layers of a page | 320,000, the rows of a section | `drawio_too_complex`, before any row is made |
| The model a read builds | 1 GiB, counted by the sizes of its types | `out_of_memory`, at the shape that passes it |
| Waypoints of a connector | 10,000 | the rest dropped, `drawio_too_many_points` |
| Connection points of a shape | the rows of a section, 320,000, less 1,024 kept for the rows the reader adds | a `points` list is cut at it; a fixed end that finds no room is glued to the whole shape, `drawio_too_many_connections` |
| Labels of a page tied to their connector | 2,000 | the label is placed as plain values, `drawio_label_not_tied` |
| A coordinate, a size | 10,000,000 px | held there, `drawio_bad_number` |
| A page size | 1 to 1,000,000 px | held to it, `drawio_bad_number` |
| A number's text | 64 bytes | no number, `drawio_bad_number` |
| `vars` kept, levels of JSON | 320,000, 64 | the rest checked and counted (`drawio_too_many_properties`); deeper is not read (`drawio_attribute_unreadable`) |
| A label, HTML or plain | 1 MiB | cut at a character, with `drawio_label_too_long` |
| Placeholders asked in a label | 1,000 | the rest of the label is left as written, `drawio_placeholder_frozen` |
| The text a label comes to, with its placeholders | 1 MiB | a value is cut at a character, `drawio_label_too_long` |
| Properties of a wrapper | 320,000, the rows of a section | the rest dropped, once for the cell, `drawio_too_many_properties`; a wrapper the memory has no room for is refused before its rows are made |
| Rows of `Character` or of `Paragraph` a text names | 65,536 | the runs past them take the row before, `drawio_label_format_dropped` |
| A property's name found by a placeholder | 4,096 bytes | not found by name (its row is made) |
| The id of a page that a link names | 1,024 bytes | the link is dropped, `drawio_link_dropped` |
| Elements of a label that are followed | 64 levels | the markup below is read as the text of the 64th |
| The read's work | 1,000,000,000 steps, to start | `drawio_too_complex` |

Every loop charges the units it walks (a byte, a character, an event, a page, a node of the tree, a cell, a byte of JSON, a step of a label) to the read's work **before it runs** (`Reading::charge`), the inflate being
charged for what it made since its own cap bounds it, and a charge that would pass the budget is refused and not counted. The cells are charged five passes each (the ids, the cycles and the root, the
levels, and the lists and places twice), and by the model twice (one cell for each visit of the two passes). What a read cost is in `Report::work`, and `read_counted` gives it on a refusal too. Measures these numbers on crafted files and may lower them.

## What it never does

It never writes a draw.io file. It never renders HTML, and never hands a label to a browser engine, a web view or a script. It never fetches anything a file names (a picture's address, a font, a link, a library) and never runs anything in it (actions, animations,
scripts); the XML is the container's, which refuses a DTD and expands no entity. No input makes it recurse, panic or allocate in proportion to a claim the file makes: the
output of the inflate is held to its cap and ratio before it is kept, the Base64 and URI steps make output no larger than their input, a page's tree is consumed as its cells are read
(strings are moved, not copied) and dropped before the next page is read, the elements and the cells of a page are counted and held to their caps before any is read, and a JSON attribute is
read with its cap applied as its members go by. It uses no clock, no file system and no network, and it builds for `wasm32`.

## Tests

`tests/it` holds the vectors of the specification (`file_vectors.rs`: file rule by rule; `style_vectors.rs`: the style spec's and the rules of S-R5 to S-R9 and S-R17; each test is named after its vector or its rule), the sniff
(`sniff.rs`), the small functions of the steps on every input they can have (`steps.rs`), and the hostile inputs, counted in the units each loop walks (`hostile.rs`): a 100 MiB
bomb, a page of 64 MiB and one byte more, Base64 of 64 MiB of white space, 64 MiB of `%41`, a page of nothing but U+FFFE, nesting a million deep, a file whose pages are each under the
floor of the ratio and together past the cap, and, for the cells, **a chain of a million cells each the parent of the next, a cycle of a million, a million cells of one id, a million ids made to
collide with the renamed ones, a page of 2,000,001 elements, a million cells exactly and one more, a hundred connectors of 10,001 waypoints, 300,000 cells that each have three things wrong, JSON
nested a million deep and of a million members, and a child process under `ulimit -v` that reads the `vars` of five million members and a `backgroundImage` of four million**, each with its work
counted (five steps of cells for each cell, and the bytes of JSON once). **The model has files of its own**: `mapping_vectors.rs` (the vectors of the mapping spec, style V18, and M-PAGE, M-LAYER, M-SHAPE, M-PROTECT, M-GEO, M-FILL, M-GROUP, and what the stubs count, each named after its vector or rule), `props.rs` (every outline of the table closed and inside its box at any size and direction, every shape on the page the tiles make, a member where its group's transform puts it, a page plain and compressed the same model),
`edge_vectors.rs` (the vectors of the connectors, mapping, file V13 and style, with the glue held to `connector.add`'s, the cached values held to a full evaluation by the evaluator, and the engine's own edits of every kind of connector) and `edge_hostile.rs` (counted: 10,000 waypoints and one more, ends fixed along one box, ends on a shape of 20,000 points, thousands of connectors on one outline, thousands of labels on a long route, a million connectors refused at the model's memory, and a child under `ulimit -v 3000000` for four pages of connectors, each refused in words at 1 GiB), and `mapping_hostile.rs` (counted: a million cells that make no shape, a chain of 200 groups and one of 1,000, a million cells of one style, 100,000 distinct styles, NaN and huge geometry
at the finest tile, 320,001 layers, **100,000 layers whose names share a cut prefix and collide with the reserved ones, and 900 pages of such names** (the security finding: names were not charged and each new
one walked again the numbers the others used), ten thousand waypoints, a page past the model's memory refused after a few shapes, and a child under `ulimit -v 3000000` for pages of 350,000 hexagons, of groups and
of 320,000 layers, each refused in words at 1 GiB with the child at 1.4 GB), `text_vectors.rs` (the vectors of the text and data, mapping rule by rule, with the cached values held to a full evaluation by the evaluator), `text_hostile.rs` (counted: a million
placeholders under a chain of 190 containers, a label of 1,001 placeholders, a million percent signs, a value of 900,000 bytes named twenty times, a wrapper of 320,000 properties and one of 320,001, 3,000 names that make one
row name, labels of 120,000 runs and 30,000 paragraphs, 65,536 formats, 12,000 links and a thousand page counts that wait for the last page, names alike in all but their last bytes, and a child under `ulimit -v 3000000`
for three pages each read or refused in words) and `page_fuzz.rs`, the law of the target `mxfile_page`. The cases have `#[ignore]`d twins that time the same inputs beside a yardstick
(`cargo test -p rdrawcraft-mxfile -- --ignored`). The inputs are built in code by `rdrawcraft_testkit::mxfile`; no file made by another program is read and none is committed. `fuzz/` is the
cargo-fuzz crate of the targets `mxfile_decode`, `mxfile_read`, `mxfile_style`, `mxfile_label` and `mxfile_page`, whose laws (`fuzz/src/lib.rs`, `fuzz/src/read.rs`, `fuzz/src/style.rs`, `fuzz/src/label.rs` and `fuzz/src/page.rs`) the tests include and hold a seed corpus and random bytes to. `style_hostile.rs` counts the hostile styles (32 MiB of `;`, 200,000 named styles, a million keys, a million cells of
one style, numbers that are NaN, infinite or huge, degenerate colours) and has timed twins beside a yardstick; `style_props.rs` holds the property that a style resolved in one pass equals its pieces applied by hand.

The labels have three files and a target of their own. `label_table.rs` holds the reader to each row of S-R25's table, to S-R26 and S-R27 and to the work it counts;
`style_vectors.rs` holds style in its `label` module, beside the `style_strings`, each test named after its vector; `label_hostile.rs` has the hostile labels, counted in steps (a label of 1 MiB and one byte more, `<b>`
349,000 deep, 100,000 unclosed `<script`, a million `&amp;`, a mebibyte of stray `&`, numbers past the last character, an attribute of 900,000 bytes, 262,144 `<br>`, 200,000 list
items with no end tag, nested `<svg>` ...), with `#[ignore]`d twins beside a yardstick of labels as the editor writes them. The fuzz target `mxfile_label` (`fuzz/fuzz_targets`) reads
bytes as a plain label, an HTML label or one made of pieces a recipe chooses, with the caps made small now and then, and holds the reader to its law (`fuzz/src/label.rs`, which the
tests include as `label_fuzz.rs`).
