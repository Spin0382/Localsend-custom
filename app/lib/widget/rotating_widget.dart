import 'package:flutter/material.dart';

class RotatingWidget extends StatefulWidget {
  final Duration duration;
  final bool spinning;
  final bool reverse;
  final Widget child;

  const RotatingWidget({
    required this.duration,
    this.spinning = true,
    this.reverse = false,
    required this.child,
    super.key,
  });

  @override
  State<RotatingWidget> createState() => RotatingWidgetState();
}

class RotatingWidgetState extends State<RotatingWidget> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late final AnimationController _controller;
  late Animation<double> _turns;
  bool _appPaused = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _controller = AnimationController(vsync: this, duration: widget.duration);
    _turns = _turnsFor(widget.reverse);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(RotatingWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.reverse != widget.reverse || oldWidget.duration != widget.duration) {
      _turns = _turnsFor(widget.reverse);
      _controller
        ..stop()
        ..duration = widget.duration;
    }
    _sync();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // A paused app draws no frames, so a running ticker would jump on resume.
    _appPaused = state != AppLifecycleState.resumed;
    _sync();
  }

  Animation<double> _turnsFor(bool reverse) {
    return _controller.drive(Tween<double>(begin: 0, end: reverse ? -1 : 1));
  }

  void _sync() {
    final visible = TickerMode.valuesOf(context).enabled && !_appPaused;
    if (widget.spinning && visible) {
      if (!_controller.isAnimating) {
        _controller.repeat();
      }
    } else if (_controller.isAnimating) {
      _controller.stop();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    // The ticker only updates this transform. The boundary keeps the child raster, so a tick never repaints it.
    return RotationTransition(turns: _turns, child: RepaintBoundary(child: widget.child));
  }
}
