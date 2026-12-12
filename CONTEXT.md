# Context

**Working copy**: the Subversion checkout lazysvn runs in, given as its argument or the
current directory. Its URL, path in the repository (`^/trunk`) and revision show in the
Working copy panel.

**Panel**: one of the three boxes of the left column: Working copy, Files, Log. The focused
panel has a green border and takes the keys.

**Main pane**: the large box on the right; it shows the diff of the selected file, the
details of the selected revision, or the working copy's details.

**Mark**: a file picked with Space for the next commit, add, delete or revert. Marks live
only inside lazysvn; nothing is written into the working copy. Without marks, a commit takes
every change and the other actions take the selected file.

**Log page**: one `svn log` call of 100 revisions; the next page is read in the background
when the selection reaches the last loaded revision.

**Interactive fallback**: when svn fails because it needed a login or certificate trust,
lazysvn leaves the screen and runs the same svn command without `--non-interactive`, so svn
asks its own questions; then it returns.
