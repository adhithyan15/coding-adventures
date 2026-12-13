"""Local admission tests: mechanical bytes and real CLI evidence stay separate."""
import copy
import hashlib
import json
import os
from pathlib import Path
import random
import re
import subprocess
import sys
import tempfile
import unittest

from test_release_descriptor import compact, fixture
from scalar_affine_vm_experiment.producer_qualification import run_local_command_check

ROOT=Path(__file__).resolve().parents[5]
TEST_PATH='code/programs/python/scalar-affine-vm-experiment/tests/test_public_cli.py'
TEST_ID='test_public_cli.PublicLifecycleCliTests.test_train_resume_and_offline_inference_match_independent_oracles'
sha=lambda data:hashlib.sha256(data).hexdigest()


def inputs():
    payloads,_=fixture()
    source=[{'path':TEST_PATH,'sha256':sha((ROOT/TEST_PATH).read_bytes())}]
    tool={'name':'python','version':'fixture','abi':'fixture','platform':'fixture','sha256':'b'*64}
    command={'command_id':'nn59-public-cli-qualification','argv':['-m','unittest','-v',TEST_ID],'cwd_id':'nn59-tests','selected_tests':[TEST_ID],'test_origins':[{'test_id':TEST_ID,**source[0]}]}
    plan={'format':'NN59-local-command-plan-v1','mode':'LOCAL_DEVELOPMENT','source_revision':'a'*40,'source_files':source,'tool':tool,'command':command,'payloads':[{'name':name,'bytes':len(raw),'sha256':sha(raw)} for name,raw in sorted(payloads.items())]}
    return plan,payloads


def response(plan, *, ids=None, stdout=b'local output', stderr=b'local diagnostics'):
    ids=plan['command']['selected_tests'] if ids is None else ids
    events=compact({'format':'NN59-local-test-events-v1','collected_tests':ids,'tests':[{'id':name,'outcome':'pass'} for name in ids]})
    command={'command_id':plan['command']['command_id'],'tool_id':plan['tool']['name'],'argv':plan['command']['argv'],'cwd_id':plan['command']['cwd_id'],'returncode':0,'selected_tests':plan['command']['selected_tests'],'executed_tests':ids,'stdout_sha256':sha(stdout),'stderr_sha256':sha(stderr),'observations_sha256':sha(events)}
    observation={'format':'NN59-command-observation-v1','source_revision':plan['source_revision'],'source_files':plan['source_files'],'tool':plan['tool'],'test_origins':plan['command']['test_origins'],'command':command}
    return compact(observation),stdout,stderr,events


class LocalProducerAdmissionTests(unittest.TestCase):
    def test_public_api_invokes_executor_and_never_promotes_mechanical_bytes(self):
        plan,payloads=inputs();before=copy.deepcopy((plan,payloads));calls=[]
        def execute(raw):
            calls.append(raw);self.assertEqual(raw,compact(plan['command']));return response(plan)
        out=json.loads(run_local_command_check(compact(plan),payloads,execute=execute))
        self.assertEqual(len(calls),1);self.assertEqual(out,{'format':'NN59-local-command-admission-v1','status':'LOCAL_DEVELOPMENT','publishable':False,'producer_qualified':False,'descriptor_admitted':False,'evidence_commit':None,'source_revision':plan['source_revision'],'command_id':plan['command']['command_id'],'payloads':plan['payloads']})
        self.assertEqual((plan,payloads),before)

    def test_nested_observation_records_keep_the_ordered_schema(self):
        plan,payloads=inputs()
        for field in ('source_files','tool','test_origins'):
            result=list(response(plan));observation=json.loads(result[0])
            if field=='tool':observation[field]=dict(reversed(list(observation[field].items())))
            else:observation[field][0]=dict(reversed(list(observation[field][0].items())))
            result[0]=compact(observation)
            with self.subTest(field=field),self.assertRaises(ValueError):run_local_command_check(compact(plan),payloads,execute=lambda raw,result=result:tuple(result))
