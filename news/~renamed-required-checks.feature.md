Added a section to the check's PRs that lists the required checks they rename,
with the rulesets that require them and the commands to run, or changes to make
by hand, right before merging: GitHub blocks the merge until no ruleset requires
the old names. PRs that are already open get it, too, and lose it once it no
longer applies.
