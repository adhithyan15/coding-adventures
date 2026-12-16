"""templates.py -- the clinical phrase tables of the fact-first generator.

Every entry is a *fragment*: a short piece of clinical prose in which the exact
words that carry the fact are wrapped in ``[[ ... ]]``.  The brackets are the
whole labelling mechanism -- ``common.parse_markers`` strips them and records
the byte range of whatever they enclosed, so a label can never drift from its
text.

Conventions
-----------
* Negation cues ("denies", "no", "not") are INSIDE the brackets: the span of a
  negated fact must carry the negation, otherwise a span-copying model could not
  tell "pressure" from "no pressure".
* Slots in braces are filled by ``synth.py``: ``{age}`` ``{hr}`` ``{he}`` ...
* ``PRESENT[p]`` / ``NEGATED[p]`` hold full-sentence fragments.  ``ITEM[p]`` holds
  noun-phrase forms used when a section renders as a list ("PMH: HTN, T2DM").
* A predicate with no ``NEGATED`` entry is never rendered negated, because no
  natural clinical sentence says it ("no normal vital signs").

All phrases are written by hand for this generator; nothing here was produced
by a model.  Adding phrases is the cheapest way to widen the surface variety.
"""

# fmt: off
PRESENT = {
    "demographic(age_over_55)": [
        "{He_cap} is a [[{age}-year-old]] {sexword}",
        "[[{age} yo]] {sex1}",
        "[[{age}-year-old]] {sexword}",
        "[[{age}y]] {sexword}",
        "{He_cap} is [[{age} years old]]",
        "Patient is a [[{age} year old]] {sexword}",
    ],
    "demographic(age_under_40)": [
        "{He_cap} is a [[{age}-year-old]] {sexword}",
        "[[{age} yo]] {sex1}",
        "[[{age}-year-old]] {sexword}",
        "[[{age}y]] {sexword}",
        "{He_cap} is [[{age} years old]]",
        "Patient is a [[{age} year old]] {sexword}",
    ],
    "pmh(hypertension)": [
        "Past history includes [[hypertension]]",
        "{He_cap} has [[hypertension]]",
        "Known [[HTN]] on treatment",
        "{He_cap} has a history of [[high blood pressure]]",
        "{He_cap} carries a diagnosis of [[essential hypertension]]",
        "Background of [[treated hypertension]]",
    ],
    "pmh(smoker)": [
        "{He_cap} is a [[current smoker]]",
        "{He_cap} [[smokes a pack of cigarettes a day]]",
        "[[Active smoker]], about {packyears} pack-years",
        "{He_cap} [[continues to smoke]]",
        "Social history: [[smokes daily]]",
        "{He_cap} [[smokes cigarettes]] regularly",
    ],
    "pmh(diabetes)": [
        "{He_cap} has [[type 2 diabetes]]",
        "History of [[diabetes mellitus]]",
        "Known [[T2DM]] on metformin",
        "{He_cap} is [[diabetic]]",
        "Background of [[insulin-treated diabetes]]",
        "{He_cap} has [[diabetes]]",
    ],
    "pmh(prior_mi)": [
        "{He_cap} has a [[prior myocardial infarction]]",
        "History of [[MI in {miyear}]]",
        "{He_cap} [[had a heart attack {miyears} years ago]]",
        "Past history of [[previous MI]] with a stent",
        "Known [[prior MI]]",
        "{He_cap} [[suffered a myocardial infarction in {miyear}]]",
    ],
    "pmh(family_history_cad)": [
        "{His_cap} [[father had an MI at {famage}]]",
        "[[Family history of premature coronary artery disease]]",
        "{His_cap} [[mother died of a heart attack at {famage}]]",
        "[[Strong family history of CAD]]",
        "{His_cap} [[brother had bypass surgery at {famage}]]",
        "[[Family history of coronary disease]] is noted",
    ],
    "symptom_quality(pressure_like)": [
        "{He_cap} describes [[pressure-like chest pain]]",
        "Pain is described as [[a pressure]] in the centre of the chest",
        "{He_cap} reports [[chest tightness]]",
        "[[Squeezing substernal discomfort]]",
        "It feels like [[an elephant sitting on the chest]]",
        "Chief complaint is [[heavy, pressure-type chest discomfort]]",
        "{He_cap} complains of [[chest pressure]]",
        "Pain is [[tight and squeezing]]",
    ],
    "symptom_quality(sharp)": [
        "{He_cap} describes [[sharp chest pain]]",
        "The pain is [[sharp and stabbing]]",
        "[[Stabbing left-sided chest pain]]",
        "Pain is [[sharp]] in character",
        "{He_cap} reports a [[knife-like pain]] over the left chest",
    ],
    "symptom_quality(pleuritic)": [
        "Pain is [[worse with deep inspiration]]",
        "The pain is [[pleuritic]]",
        "{He_cap} notes [[pain on taking a deep breath]]",
        "[[Worsens with deep breathing]]",
        "Pain [[increases when {he} breathes in deeply]]",
    ],
    "symptom_quality(radiates_left_arm)": [
        "Pain [[radiates to the left arm]]",
        "[[Radiation down the left arm]]",
        "{He_cap} notes [[the pain spreading into the left arm]]",
        "[[Left arm radiation]] is present",
        "Discomfort [[travels down {his} left arm]]",
    ],
    "symptom_quality(radiates_both_arms)": [
        "Pain [[radiates to both arms]]",
        "[[Bilateral arm radiation]]",
        "{He_cap} notes [[the pain spreading into both arms]]",
        "Discomfort [[goes down both arms]]",
        "[[Radiating to the left and right arms]]",
    ],
    "associated_symptom(diaphoresis)": [
        "{He_cap} is [[diaphoretic]]",
        "Associated [[sweating]]",
        "{He_cap} [[broke out in a cold sweat]]",
        "There is [[associated diaphoresis]]",
        "{He_cap} reports [[profuse sweating]] with the pain",
        "{He_cap} appears [[clammy and sweaty]]",
    ],
    "associated_symptom(nausea_vomiting)": [
        "{He_cap} reports [[nausea and vomiting]]",
        "[[Nauseated with one episode of vomiting]]",
        "Associated [[nausea]]",
        "{He_cap} [[vomited twice]] during the episode",
        "There was [[nausea]] at onset",
        "{He_cap} felt [[sick to the stomach and vomited]]",
    ],
    "associated_symptom(dyspnea)": [
        "{He_cap} reports [[shortness of breath]]",
        "Associated [[dyspnea]]",
        "{He_cap} is [[short of breath]]",
        "There is [[breathlessness]] with the pain",
        "{He_cap} complains of [[difficulty breathing]]",
    ],
    "precipitator(exertional)": [
        "Pain began [[while climbing stairs]]",
        "Symptoms are [[brought on by exertion]]",
        "The pain is [[exertional]]",
        "Onset [[while walking uphill]]",
        "Pain started [[during a game of tennis]]",
        "{He_cap} developed it [[mowing the lawn]]",
        "It comes on [[with exertion]] and eases with rest",
    ],
    "precipitator(rest)": [
        "Pain began [[at rest]]",
        "Onset [[while sitting and watching television]]",
        "The pain [[woke {him} from sleep]]",
        "Pain started [[while resting in bed]]",
        "It came on [[at rest]], without any exertion",
    ],
    "precipitator(positional)": [
        "Pain is [[worse when lying flat]]",
        "The pain [[changes with position]]",
        "Symptoms are [[positional]]",
        "Pain [[worsens on leaning forward]]",
        "It is [[reproduced by twisting the trunk]]",
        "Pain is [[aggravated by movement of the torso]]",
        # ADJ48 gold mapping (vignette 03): reproducible-by-palpation / chest-wall
        # tenderness is the rulebook's `precipitator(positional)` ("often MSK").
        # OWNER DECISION PENDING REVIEW -- see DATASET.md.
        "Pain is [[reproducible on palpation of the left chest wall]]",
        "[[Tenderness over the costochondral junctions]]",
        "[[Pain reproduced by pressing on the sternum]]",
        "[[Focal chest wall tenderness]] on examination",
    ],
    "vital_signs(within_normal_limits)": [
        "[[Vital signs within normal limits]]",
        "[[Vitals normal]]",
        "[[HR {hrn}, BP {sbpn}/{dbpn}, RR 16, SpO2 98% on room air]]",
        "[[Hemodynamically stable]] on arrival",
        "[[Vital signs are normal]]",
        "Triage vitals: [[HR {hrn}, BP {sbpn}/{dbpn}, SpO2 98%]]",
    ],
    "vital_signs(tachycardia)": [
        "{He_cap} is [[tachycardic at {hr}]]",
        "[[HR {hr}]]",
        "[[Heart rate of {hr}]] on arrival",
        "[[Tachycardia to {hr} bpm]]",
        "Triage pulse [[{hr} beats per minute]]",
    ],
    "vital_signs(hypotension_with_chest_pain)": [
        "{He_cap} is [[hypotensive]]",
        "[[BP {sbph}/{dbph}]]",
        "[[Hypotensive at {sbph}/{dbph}]]",
        "Blood pressure on arrival [[{sbph}/{dbph} mmHg]]",
        "{He_cap} is [[hypotensive with a pressure of {sbph}/{dbph}]]",
    ],
    "denied(ecg_acute_st_changes)": [
        "[[ECG without acute ST changes]]",
        "[[No acute ST-T wave changes on ECG]]",
        "[[ECG shows no acute ST changes]]",
        "[[No ST changes on the EKG]]",
        "The ECG [[showed no acute ST-segment changes]]",
        "[[12-lead ECG: no acute ST changes]]",
    ],
    "ecg(new_st_elevation)": [
        "[[ST elevation in leads II, III and aVF]]",
        "ECG shows [[new ST elevation in V2-V4]]",
        "[[New ST elevations in the anterior leads]]",
        "[[ST-segment elevation in the inferior leads]]",
        "EKG: [[ST elevation in V1-V3]]",
    ],
    "ecg(new_st_depression)": [
        "[[ST depression in V4-V6]]",
        "ECG shows [[new ST depressions in the lateral leads]]",
        "[[New ST-segment depression in V5 and V6]]",
        "EKG: [[ST depression in the inferior leads]]",
    ],
    "ecg(new_t_wave_inversion)": [
        "[[New T wave inversions in V1-V4]]",
        "ECG shows [[T-wave inversion in the lateral leads]]",
        "[[T wave inversion in leads III and aVF]]",
        "EKG: [[new T-wave inversions in the anterior leads]]",
    ],
    "ecg(new_q_waves)": [
        "[[New Q waves in the inferior leads]]",
        "ECG shows [[pathologic Q waves in V1-V3]]",
        "[[New Q waves in V2-V4]]",
        "EKG: [[new Q waves in leads II, III and aVF]]",
    ],
    "biomarker(troponin_dynamic_rise)": [
        "[[Troponin rose from {t1} to {t2} ng/L]] on repeat",
        "[[Serial hs-troponin rising ({t1} to {t2} ng/L)]]",
        "[[Delta troponin positive]]",
        "[[Troponin trending up on repeat testing]]",
        "[[Repeat troponin increased from {t1} to {t2}]]",
    ],
    "biomarker(troponin_elevated_static)": [
        "[[Initial troponin elevated at {t2} ng/L]]",
        "[[hs-troponin {t2} ng/L]]",
        "[[Troponin I elevated]] on the first sample",
        "First troponin is [[above the 99th percentile at {t2} ng/L]]",
        "[[Single troponin of {t2} ng/L]]",
    ],
    "biomarker(troponin_undetectable_serial)": [
        "[[Serial troponins undetectable at 0 and 3 hours]]",
        "[[hs-troponin below 3 ng/L at 0 and 3 hours]]",
        "[[Two negative troponins three hours apart]]",
        "[[Troponin undetectable on serial testing]]",
    ],
}

NEGATED = {
    "pmh(hypertension)": [
        "[[No history of hypertension]]",
        "{He_cap} [[denies hypertension]]",
        "[[No HTN]]",
        "{He_cap} is [[not hypertensive]]",
    ],
    "pmh(smoker)": [
        "{He_cap} is a [[never smoker]]",
        "{He_cap} [[denies tobacco use]]",
        "[[Non-smoker]]",
        "[[Does not smoke]]",
    ],
    "pmh(diabetes)": [
        "[[No diabetes]]",
        "{He_cap} [[denies diabetes]]",
        "[[No history of diabetes mellitus]]",
        "{He_cap} is [[not diabetic]]",
    ],
    "pmh(prior_mi)": [
        "[[No prior MI]]",
        "[[No history of myocardial infarction]]",
        "{He_cap} [[denies any previous heart attack]]",
        "[[No prior cardiac history]]",
    ],
    "pmh(family_history_cad)": [
        "[[No family history of CAD]]",
        "[[Family history is non-contributory for heart disease]]",
        "{He_cap} [[denies a family history of premature coronary disease]]",
    ],
    "symptom_quality(pressure_like)": [
        "{He_cap} [[denies chest pressure]]",
        "[[No chest tightness]]",
        "Pain is [[not pressure-like]]",
        "{He_cap} [[does not describe the pain as pressure]]",
    ],
    "symptom_quality(sharp)": [
        "Pain is [[not sharp]]",
        "{He_cap} [[denies sharp or stabbing pain]]",
        "[[No stabbing quality]]",
    ],
    "symptom_quality(pleuritic)": [
        "Pain is [[not pleuritic]]",
        "[[No pain with deep breathing]]",
        "{He_cap} [[denies pain on inspiration]]",
        "[[Not worse with deep inspiration]]",
    ],
    "symptom_quality(radiates_left_arm)": [
        "{He_cap} [[denies radiation to the left arm]]",
        "[[No left arm radiation]]",
        "Pain [[does not radiate to the left arm]]",
    ],
    "symptom_quality(radiates_both_arms)": [
        "{He_cap} [[denies radiation to both arms]]",
        "[[No bilateral arm radiation]]",
        "Pain [[does not radiate to both arms]]",
    ],
    "associated_symptom(diaphoresis)": [
        "{He_cap} [[denies diaphoresis]]",
        "[[No sweating]]",
        "[[No associated diaphoresis]]",
        "{He_cap} [[denies any sweating]]",
    ],
    "associated_symptom(nausea_vomiting)": [
        "{He_cap} [[denies nausea or vomiting]]",
        "[[No nausea or vomiting]]",
        "[[Denies nausea]]",
        "[[No vomiting or nausea]]",
    ],
    "associated_symptom(dyspnea)": [
        "{He_cap} [[denies shortness of breath]]",
        "[[No dyspnea]]",
        "[[No shortness of breath]]",
        "{He_cap} is [[not short of breath]]",
    ],
    "precipitator(exertional)": [
        "Pain is [[not exertional]]",
        "[[Not brought on by exertion]]",
        "{He_cap} [[denies exertional onset]]",
    ],
    "precipitator(rest)": [
        "Pain [[did not start at rest]]",
        "{He_cap} [[denies pain at rest]]",
        "[[Not present at rest]]",
    ],
    "precipitator(positional)": [
        "Pain is [[not positional]]",
        "[[No positional component]]",
        "{He_cap} [[denies pain changing with position]]",
    ],
    "vital_signs(tachycardia)": [
        "{He_cap} is [[not tachycardic]]",
        "[[No tachycardia]]",
    ],
    "vital_signs(hypotension_with_chest_pain)": [
        "{He_cap} is [[not hypotensive]]",
        "[[No hypotension]]",
    ],
    "ecg(new_st_elevation)": [
        "[[No ST elevation]] on ECG",
        "ECG: [[no new ST-segment elevation]]",
    ],
    "ecg(new_st_depression)": [
        "[[No ST depression]] on ECG",
        "ECG: [[no new ST depression]]",
    ],
    "ecg(new_t_wave_inversion)": [
        "[[No T wave inversions]] on ECG",
        "ECG: [[no new T-wave inversion]]",
    ],
    "ecg(new_q_waves)": [
        "[[No new Q waves]] on ECG",
        "ECG: [[no pathologic Q waves]]",
    ],
    "biomarker(troponin_dynamic_rise)": [
        "[[No troponin rise on repeat testing]]",
        "[[No delta on serial troponin]]",
    ],
    "biomarker(troponin_elevated_static)": [
        "[[Initial troponin not elevated]]",
        "[[First troponin within the normal range]]",
    ],
}

# One sentence that negates BOTH arm-radiation predicates at once.  The same span
# is then labelled twice (two predicates, one quote) -- "denies radiation" in the
# owner's example is exactly this case.
NEGATED_BOTH_ARMS = [
    "{He_cap} [[denies any radiation of the pain to the arms]]",
    "[[No radiation to either arm]]",
    "Pain [[does not radiate to the arms]]",
    "[[Denies radiation]] of the pain",
]

# Statements a clinician would call relevant that the rulebook has no predicate
# for.  Labelled "unmapped".  (polarity "present")  Chest-wall tenderness is NOT
# here any more: it is `precipitator(positional)` (see PRESENT).
UNMAPPED_PRESENT = {
    "gi": [
        "[[Heartburn after meals]]",
        "[[History of GERD]]",
        "[[Pain worse after a large meal]]",
        "[[Sour taste in the mouth]] at night",
    ],
    "resp": [
        "[[Recent upper respiratory infection with cough]]",
        "[[Productive cough for three days]]",
        "[[Low-grade fever]]",
    ],
    "pe_risk": [
        "[[Recent long-haul flight]]",
        "[[Left calf swelling]]",
        "[[Recent knee surgery]]",
    ],
    "history": [
        "[[Hyperlipidemia]]",
        "[[BMI 34]]",
        "{He_cap} takes [[lisinopril and atorvastatin]]",
        "[[Former smoker, quit ten years ago]]",
        "[[Cocaine use]] reported last night",
        "[[Long history of anxiety]]",
        "[[History of panic attacks]]",
        "[[Chronic kidney disease stage 3]]",
    ],
    "context": [
        "[[Episode lasted about 20 minutes]]",
        "[[Pain has been intermittent for three days]]",
        "[[Recently lifted heavy boxes]]",
        "[[Emotional stress at work this week]]",
    ],
    "age_mid": [
        "{He_cap} is a [[{age}-year-old]] {sexword}",
        "[[{age} yo]] {sex1}",
    ],
}
UNMAPPED_NEGATED = [
    "[[No fever]]",
    "[[No leg swelling]]",
    "{He_cap} [[denies recent trauma]]",
    "[[No cough]]",
    "{He_cap} [[denies recent travel]]",
    "[[No cocaine use]]",
    "{He_cap} [[denies heartburn]]",
]
UNMAPPED_PENDING = [
    "[[Troponin pending]]",
    "[[Repeat troponin pending]]",
    "[[ECG not yet done]]",
    "[[Labs pending]]",
    "[[Chest X-ray pending]]",
    "[[D-dimer sent, result pending]]",
]

# Unlabelled, clinically empty sentences.  They must contain NO rulebook
# concept (no vitals, no symptom, no history); a unit test greps them.
FILLER = [
    "{He_cap} arrived by ambulance.",
    "History obtained from the patient.",
    "{He_cap} is alert and in no acute distress.",
    "No interpreter was required.",
    "{He_cap} was brought straight to a monitored bed.",
    "The patient was seen within ten minutes of arrival.",
    "{His_cap} wife is at the bedside.",
    "Chart reviewed.",
]

# Short-form item lists for "PMH: ..." style sections.
ITEM_PMH = {
    "pmh(hypertension)": ["[[HTN]]", "[[hypertension]]", "[[high blood pressure]]"],
    "pmh(smoker)": ["[[current smoker]]", "[[smoker]]", "[[tobacco use, current]]"],
    "pmh(diabetes)": ["[[T2DM]]", "[[diabetes]]", "[[type 2 diabetes mellitus]]"],
    "pmh(prior_mi)": ["[[prior MI]]", "[[MI in {miyear}]]", "[[previous myocardial infarction]]"],
    "pmh(family_history_cad)": ["[[family history of CAD]]", "[[FHx premature coronary disease]]"],
}
# fmt: on
