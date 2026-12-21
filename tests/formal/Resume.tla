----------------------------- MODULE Resume -----------------------------
EXTENDS Naturals
CONSTANTS Runs, Blocks, Ahead

\* Positions count complete blocks, not bytes or elapsed wall time. Source
\* data is immutable and reconstructible. A run is a fresh, never reused
\* callback generation, even when resuming the same request. Runs bounds
\* starts plus resumes. This checks safety only, not eventual playback.
VARIABLES run, request, active, rendered, queued, saved, event
playback == <<run, request, active, rendered, queued, saved>>
vars == <<playback, event>>
\* Zero is a non-callback event. An empty sequence means no checkpoint.
Init ==
    /\ run = 0 /\ request = 0 /\ active = FALSE
    /\ rendered = 0 /\ queued = 0 /\ saved = <<>> /\ event = 0

Launch(id, pos) ==
    /\ run < Runs /\ run' = run + 1 /\ request' = id
    /\ active' = TRUE /\ rendered' = pos /\ queued' = pos
    /\ saved' = <<>> /\ event' = 0

\* A new request supersedes even an active run. Only an explicit resume
\* can reuse a request. Reconstruction may repeat one boundary block.
Start == Launch(run + 1, 0)
Resume ==
    /\ saved # <<>>
    /\ \E pos \in 0..saved[2] :
          /\ pos + 1 >= saved[2]
          /\ Launch(saved[1], pos)

Buffer ==
    /\ queued < Blocks /\ queued < rendered + Ahead
    /\ queued' = queued + 1
    /\ UNCHANGED <<run, request, active, rendered, saved>>

\* Rendering the last block completes playback without a checkpoint.
Play ==
    /\ rendered < queued /\ rendered' = rendered + 1
    /\ active' = (rendered' < Blocks)
    /\ UNCHANGED <<run, request, queued, saved>>

\* Stop and device loss atomically sample the sink and discard lookahead.
StopOrLoss ==
    /\ active' = FALSE /\ saved' = <<request, rendered>>
    /\ queued' = rendered
    /\ UNCHANGED <<run, request, rendered>>

\* Delayed callbacks can arrive in any order, including after shutdown.
Callback ==
    \E id \in 1..run :
        /\ event' = id
        /\ IF active /\ id = run THEN Buffer \/ Play \/ StopOrLoss
                                  ELSE UNCHANGED playback

\* Forget removes recovery rights. Inactive counters remain as witnesses.
Forget ==
    /\ saved # <<>> /\ saved' = <<>> /\ event' = 0
    /\ UNCHANGED <<run, request, active, rendered, queued>>

Next == Start \/ Resume \/ Callback \/ Forget
Spec == Init /\ [][Next]_vars

Bounds ==
    /\ run \in 0..Runs /\ request \in 0..run /\ event \in 0..run
    /\ rendered \in 0..Blocks /\ queued \in rendered..Blocks
    /\ queued <= rendered + Ahead
    /\ active => (request > 0 /\ rendered < Blocks)
    /\ ~active => queued = rendered

Checkpoint == saved # <<>> =>
    (~active /\ saved = <<request, rendered>> /\ rendered < Blocks)

\* Compare against pre-transition positions so moving both counters to
\* the queued frontier on loss cannot satisfy the checkpoint check.
SafeStep ==
    /\ (event' # 0 /\ (~active \/ event' # run)) => UNCHANGED playback
    /\ (active /\ ~active' /\ rendered' < Blocks) =>
          saved' = <<request, rendered>>
    /\ (run' # run) =>
          /\ saved' = <<>> /\ queued' = rendered' /\ active'
          /\ IF request' = request
                THEN saved # <<>> /\ rendered' <= rendered
                ELSE request' = run' /\ rendered' = 0
    /\ (~active /\ active') => run' # run
    /\ (saved = <<>> /\ ~active) => saved' = <<>>
Safety == [][SafeStep]_vars
=============================================================================
