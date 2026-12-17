import React, { useState, useEffect } from "react";
import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import Image from 'next/image';

const POINTS = [
    {
        title: 'Private by default',
        body: 'Recording and transcription run on this computer. Nothing is uploaded unless you choose an online model for notes.',
    },
    {
        title: 'You and Them',
        body: 'Your microphone and the call audio are transcribed separately, so every line shows who said it.',
    },
    {
        title: 'Notes in our format',
        body: 'Sales call, internal meeting and client review templates are built in. Add your own in the templates folder.',
    },
    {
        title: 'Works on any call',
        body: 'Zoom, Google Meet, Teams or a softphone. No bot joins the meeting.',
    },
];

export function About() {
    const [currentVersion, setCurrentVersion] = useState<string>('0.5.0');
    // Every installer says 0.5.0, so the build is what tells two of them apart.
    const [build, setBuild] = useState<string>('');

    useEffect(() => {
        getVersion().then(setCurrentVersion).catch(console.error);
        invoke<string>('app_build').then(setBuild).catch(() => undefined);
    }, []);

    return (
        <div className="p-4 space-y-5 max-h-[80vh] overflow-y-auto">
            <div className="text-center">
                <Image
                    src="/icon_128x128.png"
                    alt="SpOken logo"
                    width={72}
                    height={72}
                    className="mx-auto mb-3"
                />
                <h1 className="text-2xl font-semibold tracking-tight text-gray-900">
                    Sp<span className="brand-text">O</span>ken
                </h1>
                <span className="text-sm text-gray-500">
                    v{currentVersion}
                    {build ? `, build ${build}` : ''}
                </span>
                <p className="text-sm text-gray-600 mt-2">
                    Meeting transcription and notes that stay on your computer.
                </p>
            </div>

            <div className="grid grid-cols-2 gap-2">
                {POINTS.map(point => (
                    <div key={point.title} className="glass-tile rounded-xl p-3">
                        <h3 className="font-semibold text-sm text-gray-900 mb-1">{point.title}</h3>
                        <p className="text-xs text-gray-600 leading-relaxed">{point.body}</p>
                    </div>
                ))}
            </div>

            <div className="pt-3 border-t border-black/5 text-center">
                <p className="text-xs text-gray-400">
                    Built on Meetily, open source under the MIT licence.
                    {' '}<button className="underline" onClick={() => invoke('open_third_party_notices').catch(console.error)}>Third-party notices and source</button>
                </p>
            </div>
        </div>
    );
}
