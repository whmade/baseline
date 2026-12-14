A drafted release now has the `X.Y-maintenance` branch as its target instead of
a commit. Publishing tags the branch's latest commit, so if the branch got one
after the draft, delete the draft and re-run that commit's release run first.
