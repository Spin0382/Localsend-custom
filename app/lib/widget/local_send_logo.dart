import 'package:flutter/material.dart';
import 'package:localsend_app/gen/assets.gen.dart';

class LocalSendLogo extends StatelessWidget {
  final bool withText;

  const LocalSendLogo({required this.withText});

  @override
  Widget build(BuildContext context) {
    // Tinting the image directly avoids the per-frame saveLayer of ColorFiltered.
    // The decoder resamples to the 200px it is drawn at instead of keeping 512x512 in a texture.
    final logo = Assets.img.logo512.image(
      width: 200,
      height: 200,
      cacheWidth: 400,
      color: Theme.of(context).colorScheme.primary,
      colorBlendMode: BlendMode.srcATop,
    );

    if (withText) {
      return Column(
        children: [
          logo,
          const Text(
            'LocalSend',
            style: TextStyle(fontSize: 36, fontWeight: FontWeight.bold),
            textAlign: TextAlign.center,
          ),
        ],
      );
    } else {
      return logo;
    }
  }
}
