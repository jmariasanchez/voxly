---------------------------- MODULE Playback ----------------------------
EXTENDS Naturals

CONSTANTS Requests, Blocks, SinkCap
Tokens == 1..Requests
Workers == 3  \* Arc count includes one owner in quality::Workers
Channel == 2

\* One engine, one serialized desktop consumer, one finite stream per job.
\* Cancelled queued jobs are skipped. Collapse cancellation through receiver
\* drop into replacement/stop. Old producers retain leases, not a live sink.
\* old counts indistinguishable leases, including permanently stuck teardown.
VARIABLES latest, old, callbacks, job
vars == <<latest, old, callbacks, job>>

Fresh(t, p) == [token |-> t, phase |-> p, paused |-> FALSE,
                retry |-> FALSE, sent |-> 0, queue |-> 0, sink |-> 0,
                played |-> 0]
Idle == Fresh(0, "idle")
Live == job.phase = "run"
Busy == job.phase # "idle"
Leases == old + (IF Live THEN 1 ELSE 0)

Init == /\ latest = 0 /\ old = 0 /\ callbacks = {} /\ job = Idle

\* A cancelled job may still post app.update. Keep its token for delivery.
Cancel == /\ old' = Leases
          /\ callbacks' = IF Busy THEN callbacks \cup {job.token} ELSE callbacks
Request == /\ latest < Requests /\ Cancel
           /\ latest' = latest + 1 /\ job' = Fresh(latest + 1, "wait")
Stop == /\ Busy /\ Cancel /\ job' = Idle /\ UNCHANGED latest
Release == /\ old > 0 /\ old' = old - 1
           /\ UNCHANGED <<latest, callbacks, job>>
Toggle == /\ job.phase \in {"run", "drain"}
          /\ job' = [job EXCEPT !.paused = ~job.paused]
          /\ UNCHANGED <<latest, old, callbacks>>

\* A failed silent attempt discards private pending samples. sent counts
\* successful sends, not device playback. An interrupted send cannot retry.
Start == /\ job.phase = "wait" /\ old < Workers
         /\ job' = [job EXCEPT !.phase = "run"]
Retry == /\ Live /\ ~job.retry /\ job.sent = 0
         /\ job' = [job EXCEPT !.retry = TRUE]
Produce == /\ Live /\ job.sent < Blocks /\ job.queue < Channel
           /\ job' = [job EXCEPT !.sent = @ + 1, !.queue = @ + 1]
\* Atomic handoff omits one in-flight emit. Scale the 24-source sink bound
\* down and omit adaptive time throttling. Pausing still allows production.
Append == /\ Live /\ ~job.paused /\ job.queue > 0 /\ job.sink < SinkCap
          /\ job' = [job EXCEPT !.queue = @ - 1, !.sink = @ + 1]
Play == /\ job.phase \in {"run", "drain"} /\ ~job.paused /\ job.sink > 0
        /\ job' = [job EXCEPT !.sink = @ - 1, !.played = @ + 1]
\* Fold terminal message receipt and normal producer exit into EOF.
EOF == /\ Live /\ job.sent = Blocks /\ job.queue = 0
       /\ job' = [job EXCEPT !.phase = "drain"]
Advance == /\ Start \/ Retry \/ Produce \/ Append \/ Play \/ EOF
           /\ UNCHANGED <<latest, old, callbacks>>

\* Slot deadline, stalled receive, or final generation error. Conservatively
\* retain a failed producer until Release. Deadlines are untimed choices.
Fail == /\ \/ (job.phase = "wait" /\ old = Workers)
           \/ (Live /\ job.queue = 0 /\ ~job.paused)
        /\ old' = Leases
        /\ job' = Fresh(job.token, "error")
        /\ UNCHANGED <<latest, callbacks>>
Post == /\ job.phase = "error" \/ (job.phase = "drain" /\ job.sink = 0)
        /\ callbacks' = callbacks \cup {job.token}
        /\ job' = [job EXCEPT !.phase = "posted"]
        /\ UNCHANGED <<latest, old>>
Deliver(t) == /\ t \in callbacks /\ callbacks' = callbacks \ {t}
              /\ job' = IF job.token = t THEN Idle ELSE job
              /\ UNCHANGED <<latest, old>>

Work == Advance \/ Fail \/ Post \/ (\E t \in Tokens : Deliver(t))
Next == Request \/ Stop \/ Toggle \/ Release \/ Work \/ (~Busy /\ UNCHANGED vars)
\* No fairness for users or stuck producers. With finite input every Work
\* step consumes finite work or advances phase, including the single retry.
Spec == Init /\ [][Next]_vars /\ WF_vars(Work)

Bounds == /\ latest \in 0..Requests /\ old \in 0..Workers /\ Leases <= Workers
          /\ callbacks \subseteq 1..latest
          /\ job.queue \in 0..Channel /\ job.sink \in 0..SinkCap
          /\ job.sent \in 0..Blocks /\ job.played \in 0..Blocks
          /\ job.sent = job.queue + job.sink + job.played
LatestWins == /\ Busy => (job.token = latest /\ latest > 0)
              /\ ~Busy => job = Idle
              /\ (job.token \in callbacks) = (job.phase = "posted")
SafeStep == /\ (~job.retry /\ job'.retry) => job.sent = 0
            /\ (job'.played > job.played) => (~job.paused /\ job.token = latest)
            /\ \A t \in callbacks : (t # job.token /\ Deliver(t)) => UNCHANGED job
Safety == [][SafeStep]_vars
\* Stable unpaused requests must resolve even if all leases are stuck.
\* A successfully generated tail must actually play unless superseded/stopped.
Progress == (<>[](~job.paused)) =>
            /\ (Busy ~> ~Busy)
            /\ \A t \in Tokens :
                 (job.token = t /\ job.phase = "drain") ~>
                 (job.token # t \/ job.played = Blocks)
=============================================================================
